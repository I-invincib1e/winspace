//! Option C · Lean Native Rust Assistant (`--features assistant`).
//! Frozen shared contracts (`voice`, `vision`, `control`, `overlay`, `json`, `provider`, `policy`)
//! plus UI-thread runtime coordinator (`AssistantHost` / `AssistantView`).
#![allow(dead_code)]

pub mod control;
pub mod json;
pub mod overlay;
pub mod policy;
pub mod provider;
pub mod vision;
pub mod voice;

use std::env;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use inv_island::{NOTE_CAP, NoteEdit};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const AUDIO_SAMPLE_RATE: u32 = 16_000;
pub const MAX_AUDIO_SECS: u32 = 30;
pub const MAX_IMAGE_DIM: u32 = 1280;
pub const MAX_UI_NODES: usize = 40;
pub const MAX_UI_DEPTH: usize = 4;
pub const MAX_PLAN_STEPS: usize = 8;
pub const RETICLE_PREVIEW_MS: u32 = 600;
pub const WM_ASSISTANT_EVENT: u32 = WM_APP + 8;

/// 16 kHz mono 16-bit PCM audio wrapped as an in-memory RIFF WAV clip.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioClip {
    pub wav_bytes: Vec<u8>,
    pub duration_ms: u32,
    pub peak_rms: f32,
}

/// On-demand scaled screen capture encoded in-memory as JPEG.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenFrame {
    pub jpeg_bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Captured desktop/monitor bounds `[left, top, right, bottom]` in screen pixels.
    pub screen_rect: [i32; 4],
    pub target_title: String,
}

/// Password-redacted UI Automation snapshot node for the foreground window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiNode {
    pub name: String,
    pub role: String,
    /// Screen-pixel bounds `[left, top, right, bottom]`.
    pub bounds: [i32; 4],
    pub enabled: bool,
    pub is_password: bool,
    pub value_preview: Option<String>,
}

/// Typed bounded desktop action produced by a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopAction {
    Click { x: i32, y: i32 },
    DoubleClick { x: i32, y: i32 },
    Scroll { x: i32, y: i32, delta_y: i32 },
    TypeText { text: String },
    Shortcut { keys: Vec<String> },
    WaitMs { ms: u64 },
}

impl DesktopAction {
    /// Returns screen-pixel target point when this action targets a cursor location.
    pub fn target_point(&self) -> Option<(i32, i32)> {
        match *self {
            Self::Click { x, y } | Self::DoubleClick { x, y } | Self::Scroll { x, y, .. } => {
                Some((x, y))
            }
            Self::TypeText { .. } | Self::Shortcut { .. } | Self::WaitMs { .. } => None,
        }
    }
}

/// Bounded action plan proposed by the LLM provider (`<= MAX_PLAN_STEPS`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionPlan {
    pub summary: String,
    pub steps: Vec<DesktopAction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskLevel {
    Observe,
    Confirm,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ApprovalToken(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyDecision {
    pub risk: RiskLevel,
    pub requires_confirmation: bool,
    pub reason: String,
    pub blocked_indices: Vec<usize>,
    pub token: Option<ApprovalToken>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProviderKind {
    #[default]
    OpenAiCompat,
    Gemini,
}

/// Runtime assistant configuration sourced from process environment variables.
/// Keys are kept strictly in memory and never logged or written to disk.
#[derive(Clone, PartialEq, Eq)]
pub struct AssistantConfig {
    pub provider: ProviderKind,
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
    pub speak_replies: bool,
}

impl std::fmt::Debug for AssistantConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AssistantConfig")
            .field("provider", &self.provider)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("speak_replies", &self.speak_replies)
            .finish()
    }
}

impl AssistantConfig {
    pub fn from_env() -> Self {
        let provider_env = env::var("INV_ASSISTANT_PROVIDER").unwrap_or_default();
        let has_gemini = env::var("GEMINI_API_KEY").is_ok_and(|v| !v.trim().is_empty());
        let has_openai = env::var("OPENAI_API_KEY").is_ok_and(|v| !v.trim().is_empty());
        let provider = match provider_env.trim().to_ascii_lowercase().as_str() {
            "gemini" => ProviderKind::Gemini,
            "openai" | "openai-compat" | "ollama" | "groq" => ProviderKind::OpenAiCompat,
            _ if has_gemini && !has_openai => ProviderKind::Gemini,
            _ => ProviderKind::OpenAiCompat,
        };
        let default_url = match provider {
            ProviderKind::OpenAiCompat => "https://api.openai.com/v1".to_string(),
            ProviderKind::Gemini => "https://generativelanguage.googleapis.com/v1beta".to_string(),
        };
        let default_model = match provider {
            ProviderKind::OpenAiCompat => "gpt-4o-mini".to_string(),
            ProviderKind::Gemini => "gemini-2.5-flash".to_string(),
        };
        let base_url = env::var("INV_ASSISTANT_BASE_URL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(default_url);
        let model = env::var("INV_ASSISTANT_MODEL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(default_model);
        let api_key = env::var("INV_ASSISTANT_API_KEY")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| match provider {
                ProviderKind::Gemini => env::var("GEMINI_API_KEY").ok(),
                ProviderKind::OpenAiCompat => env::var("OPENAI_API_KEY").ok(),
            })
            .filter(|v| !v.trim().is_empty());
        let speak_replies = env::var("INV_ASSISTANT_SPEAK")
            .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "TRUE"));
        Self {
            provider,
            base_url,
            model,
            api_key,
            speak_replies,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssistantContext {
    pub prompt: String,
    pub screen: Option<ScreenFrame>,
    pub ui_nodes: Vec<UiNode>,
    pub self_hwnd_isize: isize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderReply {
    pub answer_text: String,
    pub plan: Option<ActionPlan>,
}

/// UI snapshot rendered cleanly by both `--cards` (`Panel`) and `--liquid` layouts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssistantView {
    pub status: String,
    pub prompt: String,
    pub caret: usize,
    pub editing_prompt: bool,
    pub answer: String,
    pub include_screen: bool,
    pub mic_active: bool,
    pub busy: bool,
    pub approval_summary: Option<String>,
    pub target_coords: Option<(i32, i32)>,
}

impl Default for AssistantView {
    fn default() -> Self {
        Self {
            status: "Ready".into(),
            prompt: String::new(),
            caret: 0,
            editing_prompt: false,
            answer: String::new(),
            include_screen: true,
            mic_active: false,
            busy: false,
            approval_summary: None,
            target_coords: None,
        }
    }
}

enum WorkerMsg {
    TurnDone {
        epoch: u64,
        transcript: Option<String>,
        reply: Result<ProviderReply, String>,
        ui_nodes: Vec<UiNode>,
        screen_rect: [i32; 4],
    },
    ExecDone {
        epoch: u64,
        result: Result<String, String>,
    },
}

struct PendingApproval {
    plan: ActionPlan,
    token: ApprovalToken,
    monitor_bounds: [i32; 4],
}

/// Coordinates push-to-talk WASAPI capture, vision/UIA context, provider turns,
/// `PolicyEngine` confirmation, mint reticle preview, and bounded `SendInput`.
pub struct AssistantHost {
    hwnd: isize,
    policy: policy::PolicyEngine,
    recorder: Option<voice::MicRecorder>,
    reticle: Option<overlay::TargetReticle>,
    prompt: String,
    caret: usize,
    editing_prompt: bool,
    include_screen: bool,
    busy: bool,
    status: String,
    answer: String,
    pending: Option<PendingApproval>,
    pending_answer_on_approve: String,
    epoch: u64,
    cancel_flag: Arc<AtomicBool>,
    tx: Sender<WorkerMsg>,
    rx: Receiver<WorkerMsg>,
}

impl AssistantHost {
    pub fn new(hwnd: isize) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            hwnd,
            policy: policy::PolicyEngine::new(),
            recorder: None,
            reticle: None,
            prompt: String::new(),
            caret: 0,
            editing_prompt: false,
            include_screen: true,
            busy: false,
            status: "Ready".into(),
            answer: String::new(),
            pending: None,
            pending_answer_on_approve: String::new(),
            epoch: 1,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            tx,
            rx,
        }
    }

    pub fn mic_active(&self) -> bool {
        self.recorder.is_some()
    }

    pub fn has_pending_or_active(&self) -> bool {
        self.recorder.is_some()
            || self.busy
            || self.pending.is_some()
            || self.reticle.is_some()
            || self.editing_prompt
    }

    pub fn view(&self) -> AssistantView {
        let (approval_summary, target_coords) = match &self.pending {
            Some(p) => (
                Some(p.plan.summary.clone()),
                p.plan.steps.iter().find_map(DesktopAction::target_point),
            ),
            None => (None, None),
        };
        AssistantView {
            status: self.status.clone(),
            prompt: self.prompt.clone(),
            caret: self.caret,
            editing_prompt: self.editing_prompt,
            answer: self.answer.clone(),
            include_screen: self.include_screen,
            mic_active: self.recorder.is_some(),
            busy: self.busy,
            approval_summary,
            target_coords,
        }
    }

    pub fn set_editing(&mut self, editing: bool) {
        self.editing_prompt = editing;
        if editing && self.caret > self.prompt.len() {
            self.caret = self.prompt.len();
        }
    }

    /// Applies an edit to the prompt buffer; returns `true` when Enter should submit the prompt.
    pub fn edit_prompt(&mut self, edit: NoteEdit) -> bool {
        use NoteEdit::*;
        if matches!(edit, NewLine) {
            self.editing_prompt = false;
            return !self.prompt.trim().is_empty();
        }
        let i = self.caret.min(self.prompt.len());
        let left = self.prompt[..i]
            .char_indices()
            .next_back()
            .map_or(0, |(p, _)| p);
        let right = self.prompt[i..]
            .chars()
            .next()
            .map_or(i, |c| i + c.len_utf8());
        match edit {
            Clear => {
                self.prompt.clear();
                self.caret = 0;
            }
            Replace(text) => {
                self.prompt.clear();
                self.caret = 0;
                self.edit_prompt(Paste(text));
            }
            Paste(text) => {
                for c in text.chars().filter(|c| !c.is_control()) {
                    if self.prompt.len() + c.len_utf8() > NOTE_CAP {
                        break;
                    }
                    self.prompt.insert(self.caret, c);
                    self.caret += c.len_utf8();
                }
            }
            Insert(c) if !c.is_control() && self.prompt.len() + c.len_utf8() <= NOTE_CAP => {
                self.prompt.insert(i, c);
                self.caret = i + c.len_utf8();
            }
            Backspace if i > 0 => {
                self.prompt.drain(left..i);
                self.caret = left;
            }
            Delete if i < self.prompt.len() => {
                self.prompt.drain(i..right);
            }
            Left => self.caret = left,
            Right => self.caret = right,
            Home => self.caret = 0,
            End => self.caret = self.prompt.len(),
            _ => {}
        }
        false
    }

    pub fn toggle_screen(&mut self) {
        self.include_screen = !self.include_screen;
        self.status = if self.include_screen {
            "Screen capture on".into()
        } else {
            "Screen capture off".into()
        };
    }

    pub fn toggle_mic(&mut self) {
        if let Some(rec) = self.recorder.take() {
            match rec.stop() {
                Ok(clip) if !clip.wav_bytes.is_empty() => self.spawn_turn(Some(clip)),
                Ok(_) => self.status = "No audio captured".into(),
                Err(e) => self.status = truncate_status(&e),
            }
            return;
        }
        if self.busy {
            return;
        }
        self.clear_pending_approval();
        match voice::MicRecorder::start() {
            Ok(rec) => {
                self.recorder = Some(rec);
                self.status = "Listening…".into();
            }
            Err(e) => self.status = truncate_status(&e),
        }
    }

    pub fn submit_prompt(&mut self) {
        if self.busy || self.recorder.is_some() {
            return;
        }
        if self.prompt.trim().is_empty() && !self.include_screen {
            self.status = "Enter a prompt or enable screen".into();
            return;
        }
        self.spawn_turn(None);
    }

    pub fn approve_pending(&mut self) {
        if self.busy {
            return;
        }
        let Some(pending) = self.pending.take() else {
            return;
        };
        if let Err(e) = self.policy.consume_approval(pending.token, &pending.plan) {
            self.reticle = None;
            self.status = truncate_status(&e);
            return;
        }
        if let Some((x, y)) = pending
            .plan
            .steps
            .iter()
            .find_map(DesktopAction::target_point)
        {
            self.reticle = overlay::TargetReticle::show_point(x, y, RETICLE_PREVIEW_MS).ok();
        }
        let cfg = AssistantConfig::from_env();
        let hwnd = self.hwnd;
        let epoch = self.next_epoch();
        let cancel = self.cancel_flag.clone();
        let tx = self.tx.clone();
        let answer_after = std::mem::take(&mut self.pending_answer_on_approve);
        self.busy = true;
        self.status = "Running approved actions…".into();
        let _ = thread::Builder::new()
            .name("assistant-exec".into())
            .spawn(move || {
                let mut err_msg = None;
                for step in &pending.plan.steps {
                    if cancel.load(Ordering::Acquire) {
                        err_msg = Some("Cancelled".to_string());
                        break;
                    }
                    if let Err(e) = control::execute_action(step, hwnd, pending.monitor_bounds) {
                        err_msg = Some(e);
                        break;
                    }
                }
                if err_msg.is_none() && cfg.speak_replies && !answer_after.trim().is_empty() {
                    let _ = voice::speak_text(&answer_after);
                }
                let result = match err_msg {
                    Some(e) => Err(e),
                    None => Ok(if answer_after.is_empty() {
                        "Action completed.".into()
                    } else {
                        answer_after
                    }),
                };
                let _ = tx.send(WorkerMsg::ExecDone { epoch, result });
                post_assistant_event(hwnd);
            });
    }

    pub fn deny_or_cancel(&mut self) {
        self.stop_recorder_quiet();
        self.next_epoch();
        self.busy = false;
        self.editing_prompt = false;
        self.clear_pending_approval();
        self.status = "Cancelled".into();
    }

    /// Wipes sensitive audio, screen, prompt, answer, and approval tokens on Lock or Exit.
    pub fn wipe_sensitive(&mut self) {
        self.stop_recorder_quiet();
        self.next_epoch();
        self.busy = false;
        self.prompt.clear();
        self.caret = 0;
        self.editing_prompt = false;
        self.answer.clear();
        self.clear_pending_approval();
        self.status = "Cleared".into();
    }

    pub fn poll_events(&mut self) -> bool {
        let mut changed = false;
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                WorkerMsg::TurnDone {
                    epoch,
                    transcript,
                    reply,
                    ui_nodes,
                    screen_rect,
                } if epoch == self.epoch => {
                    self.busy = false;
                    changed = true;
                    if let Some(t) = transcript
                        && !t.trim().is_empty()
                    {
                        self.prompt = t.chars().take(NOTE_CAP).collect();
                        self.caret = self.prompt.len();
                    }
                    match reply {
                        Ok(reply) => self.handle_reply(reply, &ui_nodes, screen_rect),
                        Err(e) => self.status = truncate_status(&e),
                    }
                }
                WorkerMsg::ExecDone { epoch, result } if epoch == self.epoch => {
                    self.busy = false;
                    self.reticle = None;
                    changed = true;
                    match result {
                        Ok(ans) => {
                            self.answer = ans;
                            self.status = "Done".into();
                        }
                        Err(e) => self.status = truncate_status(&e),
                    }
                }
                _ => {}
            }
        }
        changed
    }

    fn handle_reply(&mut self, reply: ProviderReply, ui_nodes: &[UiNode], screen_rect: [i32; 4]) {
        self.clear_pending_approval();
        if let Some(plan) = reply.plan {
            let decision = self.policy.evaluate(&plan, ui_nodes);
            match decision.risk {
                RiskLevel::Blocked => {
                    self.answer = reply.answer_text;
                    self.status = truncate_status(&format!("Blocked: {}", decision.reason));
                }
                RiskLevel::Confirm => {
                    if let Some(token) = decision.token {
                        if let Some((x, y)) =
                            plan.steps.iter().find_map(DesktopAction::target_point)
                        {
                            self.reticle =
                                overlay::TargetReticle::show_point(x, y, RETICLE_PREVIEW_MS).ok();
                        }
                        self.pending_answer_on_approve = reply.answer_text;
                        self.pending = Some(PendingApproval {
                            plan,
                            token,
                            monitor_bounds: screen_rect,
                        });
                        self.status = "Approve action?".into();
                    } else {
                        self.status = "Approval token missing".into();
                    }
                }
                RiskLevel::Observe => {
                    self.commit_observe_answer(reply.answer_text);
                }
            }
        } else {
            self.commit_observe_answer(reply.answer_text);
        }
    }

    fn commit_observe_answer(&mut self, text: String) {
        self.answer = text.clone();
        self.status = "Done".into();
        let cfg = AssistantConfig::from_env();
        if cfg.speak_replies && !text.trim().is_empty() {
            let _ = thread::Builder::new()
                .name("assistant-tts".into())
                .spawn(move || {
                    let _ = voice::speak_text(&text);
                });
        }
    }

    fn spawn_turn(&mut self, audio: Option<AudioClip>) {
        self.clear_pending_approval();
        self.busy = true;
        self.status = if audio.is_some() {
            "Transcribing & thinking…".into()
        } else {
            "Thinking…".into()
        };
        let cfg = AssistantConfig::from_env();
        let include_screen = self.include_screen;
        let prompt_fallback = self.prompt.clone();
        let hwnd = self.hwnd;
        let epoch = self.next_epoch();
        let cancel = self.cancel_flag.clone();
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("assistant-turn".into())
            .spawn(move || {
                let ui_nodes = control::capture_foreground_uia(hwnd).unwrap_or_default();
                let screen = if include_screen {
                    vision::capture_desktop_excluding(hwnd, true).ok()
                } else {
                    None
                };
                let screen_rect = screen
                    .as_ref()
                    .map_or([0, 0, 1920, 1080], |s| s.screen_rect);
                let mut transcript = None;
                let mut prompt_text = prompt_fallback;
                if let Some(clip) = audio {
                    match provider::transcribe_audio(&cfg, &clip) {
                        Ok(t) => {
                            transcript = Some(t.clone());
                            prompt_text = t;
                        }
                        Err(e) => {
                            let _ = tx.send(WorkerMsg::TurnDone {
                                epoch,
                                transcript: None,
                                reply: Err(e),
                                ui_nodes,
                                screen_rect,
                            });
                            post_assistant_event(hwnd);
                            return;
                        }
                    }
                }
                if cancel.load(Ordering::Acquire) {
                    return;
                }
                let ctx = AssistantContext {
                    prompt: if prompt_text.trim().is_empty() {
                        "Describe what is on screen briefly.".into()
                    } else {
                        prompt_text
                    },
                    screen,
                    ui_nodes: ui_nodes.clone(),
                    self_hwnd_isize: hwnd,
                };
                let reply = provider::complete_turn(&cfg, &ctx);
                let _ = tx.send(WorkerMsg::TurnDone {
                    epoch,
                    transcript,
                    reply,
                    ui_nodes,
                    screen_rect,
                });
                post_assistant_event(hwnd);
            });
    }

    fn clear_pending_approval(&mut self) {
        self.pending = None;
        self.pending_answer_on_approve.clear();
        self.reticle = None;
        self.policy.invalidate_all();
    }

    fn stop_recorder_quiet(&mut self) {
        if let Some(rec) = self.recorder.take() {
            rec.cancel();
            let _ = rec.stop();
        }
    }

    fn next_epoch(&mut self) -> u64 {
        self.epoch = self.epoch.wrapping_add(1).max(1);
        self.cancel_flag.store(true, Ordering::Release);
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        self.epoch
    }
}

fn truncate_status(msg: &str) -> String {
    let clean: String = msg.chars().filter(|c| !c.is_control()).take(48).collect();
    if clean.is_empty() {
        "Error".into()
    } else {
        clean
    }
}

fn post_assistant_event(hwnd: isize) {
    if hwnd != 0 {
        // SAFETY: `hwnd` is the active top-level window owning `WM_ASSISTANT_EVENT`.
        unsafe { PostMessageW(hwnd as HWND, WM_ASSISTANT_EVENT, 0, 0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_prompt_edit_utf8_and_submit() {
        let mut host = AssistantHost::new(0);
        host.set_editing(true);
        assert!(!host.edit_prompt(NoteEdit::Paste("Check café screen".into())));
        assert_eq!(host.view().prompt, "Check café screen");
        assert!(!host.edit_prompt(NoteEdit::Backspace));
        assert_eq!(host.view().prompt, "Check café scree");
        assert!(host.edit_prompt(NoteEdit::NewLine));
        assert!(!host.view().editing_prompt);
    }

    #[test]
    fn host_wipe_and_cancel_invalidate_tokens_and_buffers() {
        let mut host = AssistantHost::new(0);
        let plan = ActionPlan {
            summary: "Click button".into(),
            steps: vec![DesktopAction::Click { x: 100, y: 120 }],
        };
        let decision = host.policy.evaluate(&plan, &[]);
        let token = decision.token.expect("confirm token");
        host.pending = Some(PendingApproval {
            plan: plan.clone(),
            token,
            monitor_bounds: [0, 0, 1920, 1080],
        });
        host.edit_prompt(NoteEdit::Paste("Secret draft".into()));
        host.answer = "Sensitive answer".into();
        host.wipe_sensitive();
        let view = host.view();
        assert!(view.prompt.is_empty());
        assert!(view.answer.is_empty());
        assert!(view.approval_summary.is_none());
        assert!(host.policy.consume_approval(token, &plan).is_err());
    }
}

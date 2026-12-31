//! Risk tiering, approval token verification & bounded step checks (Agent 4).
#![allow(dead_code)]

use std::collections::BTreeMap;

use super::{
    ActionPlan, ApprovalToken, DesktopAction, MAX_PLAN_STEPS, PolicyDecision, RiskLevel, UiNode,
};

const MAX_WAIT_MS: u64 = 5_000;
const MAX_TYPE_CHARS: usize = 500;

#[derive(Debug)]
pub struct PolicyEngine {
    next_nonce: u64,
    pending: BTreeMap<u64, u64>,
}

impl Default for PolicyEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl PolicyEngine {
    pub fn new() -> Self {
        Self {
            next_nonce: 1,
            pending: BTreeMap::new(),
        }
    }

    /// Evaluates an `ActionPlan` against bounded-execution and password-redaction rules.
    pub fn evaluate(&mut self, plan: &ActionPlan, ui_nodes: &[UiNode]) -> PolicyDecision {
        let mut blocked_indices = Vec::new();
        let mut first_reason: Option<&'static str> = None;
        for (idx, step) in plan.steps.iter().enumerate() {
            let reason = if idx >= MAX_PLAN_STEPS {
                Some("plan exceeds 8 step limit")
            } else {
                step_block_reason(step, ui_nodes)
            };
            if let Some(msg) = reason {
                blocked_indices.push(idx);
                first_reason.get_or_insert(msg);
            }
        }
        if let Some(reason) = first_reason {
            return PolicyDecision {
                risk: RiskLevel::Blocked,
                requires_confirmation: false,
                reason: reason.into(),
                blocked_indices,
                token: None,
            };
        }
        if plan
            .steps
            .iter()
            .all(|s| matches!(s, DesktopAction::WaitMs { .. }))
        {
            return PolicyDecision {
                risk: RiskLevel::Observe,
                requires_confirmation: false,
                reason: if plan.steps.is_empty() {
                    "no desktop actions requested"
                } else {
                    "wait-only observation plan"
                }
                .into(),
                blocked_indices: Vec::new(),
                token: None,
            };
        }
        let token = self.issue_token(plan_digest(plan));
        PolicyDecision {
            risk: RiskLevel::Confirm,
            requires_confirmation: true,
            reason: "desktop action plan requires user confirmation".into(),
            blocked_indices: Vec::new(),
            token: Some(token),
        }
    }

    /// Consumes a single-use approval token only if it matches the exact evaluated plan.
    pub fn consume_approval(
        &mut self,
        token: ApprovalToken,
        plan: &ActionPlan,
    ) -> Result<(), String> {
        let expected = self
            .pending
            .remove(&token.0)
            .ok_or_else(|| "approval token missing or already consumed".to_string())?;
        if expected != plan_digest(plan) {
            return Err("action plan modified after approval".into());
        }
        Ok(())
    }

    /// Drops all pending approval tokens (e.g. on Lock, Cancel, or Exit).
    pub fn invalidate_all(&mut self) {
        self.pending.clear();
    }

    fn issue_token(&mut self, digest: u64) -> ApprovalToken {
        loop {
            let nonce = self.next_nonce;
            self.next_nonce = self.next_nonce.wrapping_add(1).max(1);
            let raw = splitmix64(nonce ^ digest.rotate_left(19)) | 1;
            if let std::collections::btree_map::Entry::Vacant(e) = self.pending.entry(raw) {
                e.insert(digest);
                return ApprovalToken(raw);
            }
        }
    }
}

fn step_block_reason(step: &DesktopAction, ui_nodes: &[UiNode]) -> Option<&'static str> {
    if let Some((x, y)) = step.target_point()
        && ui_nodes
            .iter()
            .any(|n| n.is_password && point_in_bounds(x, y, n.bounds))
    {
        return Some("point action targets a password field");
    }
    match step {
        DesktopAction::WaitMs { ms } if *ms > MAX_WAIT_MS => Some("wait_ms exceeds 5000 ms limit"),
        DesktopAction::TypeText { text }
            if text.is_empty() || text.chars().count() > MAX_TYPE_CHARS =>
        {
            Some("type_text must be 1..=500 characters")
        }
        DesktopAction::Shortcut { keys }
            if keys.is_empty() || keys.iter().any(|k| k.trim().is_empty()) =>
        {
            Some("shortcut keys cannot be empty")
        }
        DesktopAction::Shortcut { keys } if is_dangerous_shortcut(keys) => {
            Some("dangerous system shortcut blocked")
        }
        _ => None,
    }
}

fn point_in_bounds(x: i32, y: i32, [l, t, r, b]: [i32; 4]) -> bool {
    l < r && t < b && x >= l && x < r && y >= t && y < b
}

fn normalize_key(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "control" | "ctrl" | "lctrl" | "rctrl" | "lcontrol" | "rcontrol" => "ctrl".into(),
        "alt" | "menu" | "lalt" | "ralt" | "lmenu" | "rmenu" => "alt".into(),
        "shift" | "lshift" | "rshift" => "shift".into(),
        "win" | "lwin" | "rwin" | "windows" | "super" | "meta" | "cmd" => "win".into(),
        "delete" | "del" => "del".into(),
        "escape" | "esc" => "esc".into(),
        other => other.into(),
    }
}

fn is_dangerous_shortcut(keys: &[String]) -> bool {
    let mut norm: Vec<String> = keys
        .iter()
        .flat_map(|k| k.split('+'))
        .map(normalize_key)
        .filter(|k| !k.is_empty())
        .collect();
    norm.sort();
    norm.dedup();
    let refs: Vec<&str> = norm.iter().map(String::as_str).collect();
    matches!(
        refs.as_slice(),
        ["r", "win"]
            | ["alt", "ctrl", "del"]
            | ["ctrl", "esc", "shift"]
            | ["alt", "f4"]
            | ["l", "win"]
            | ["win", "x"]
    )
}

fn feed(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h = (*h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
}

fn feed_str(h: &mut u64, s: &str) {
    feed(h, &(s.len() as u64).to_le_bytes());
    feed(h, s.as_bytes());
}

fn plan_digest(plan: &ActionPlan) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    feed_str(&mut h, &plan.summary);
    feed(&mut h, &(plan.steps.len() as u64).to_le_bytes());
    for step in &plan.steps {
        match step {
            DesktopAction::Click { x, y } => {
                feed(&mut h, &[1]);
                feed(&mut h, &x.to_le_bytes());
                feed(&mut h, &y.to_le_bytes());
            }
            DesktopAction::DoubleClick { x, y } => {
                feed(&mut h, &[2]);
                feed(&mut h, &x.to_le_bytes());
                feed(&mut h, &y.to_le_bytes());
            }
            DesktopAction::Scroll { x, y, delta_y } => {
                feed(&mut h, &[3]);
                feed(&mut h, &x.to_le_bytes());
                feed(&mut h, &y.to_le_bytes());
                feed(&mut h, &delta_y.to_le_bytes());
            }
            DesktopAction::TypeText { text } => {
                feed(&mut h, &[4]);
                feed_str(&mut h, text);
            }
            DesktopAction::Shortcut { keys } => {
                feed(&mut h, &[5]);
                feed(&mut h, &(keys.len() as u64).to_le_bytes());
                for k in keys {
                    feed_str(&mut h, k);
                }
            }
            DesktopAction::WaitMs { ms } => {
                feed(&mut h, &[6]);
                feed(&mut h, &ms.to_le_bytes());
            }
        }
    }
    h
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

#[cfg(test)]
mod tests {
    use super::PolicyEngine;
    use crate::assistant::{ActionPlan, DesktopAction, RiskLevel, UiNode};

    fn plan(steps: Vec<DesktopAction>) -> ActionPlan {
        ActionPlan {
            summary: "test".into(),
            steps,
        }
    }

    #[test]
    fn classifies_observe_and_confirm_with_single_use_token() {
        let mut engine = PolicyEngine::new();
        let obs = engine.evaluate(&plan(vec![DesktopAction::WaitMs { ms: 500 }]), &[]);
        assert_eq!(obs.risk, RiskLevel::Observe);
        assert!(!obs.requires_confirmation && obs.token.is_none());

        let act = plan(vec![DesktopAction::Click { x: 40, y: 50 }]);
        let dec = engine.evaluate(&act, &[]);
        assert_eq!(dec.risk, RiskLevel::Confirm);
        assert!(dec.requires_confirmation);
        let tok = dec.token.expect("approval token");

        let mut mutated = act.clone();
        mutated.steps.push(DesktopAction::WaitMs { ms: 10 });
        assert!(engine.consume_approval(tok, &mutated).is_err());
        assert!(engine.consume_approval(tok, &act).is_err());

        let tok2 = engine.evaluate(&act, &[]).token.expect("second token");
        assert!(engine.consume_approval(tok2, &act).is_ok());
        assert!(engine.consume_approval(tok2, &act).is_err());

        let tok3 = engine.evaluate(&act, &[]).token.expect("third token");
        engine.invalidate_all();
        assert!(engine.consume_approval(tok3, &act).is_err());
    }

    #[test]
    fn blocks_excess_steps_dangerous_shortcuts_and_password_targets() {
        let mut engine = PolicyEngine::new();
        let dec = engine.evaluate(&plan(vec![DesktopAction::WaitMs { ms: 10 }; 9]), &[]);
        assert_eq!(dec.risk, RiskLevel::Blocked);
        assert_eq!(dec.blocked_indices, vec![8]);
        assert!(dec.token.is_none());

        let win_r = plan(vec![DesktopAction::Shortcut {
            keys: vec!["Win".into(), "R".into()],
        }]);
        assert_eq!(engine.evaluate(&win_r, &[]).risk, RiskLevel::Blocked);

        let nodes = [UiNode {
            name: "Password".into(),
            role: "Edit".into(),
            bounds: [100, 100, 300, 140],
            enabled: true,
            is_password: true,
            value_preview: None,
        }];
        let pw_dec = engine.evaluate(&plan(vec![DesktopAction::Click { x: 150, y: 120 }]), &nodes);
        assert_eq!(pw_dec.risk, RiskLevel::Blocked);
        assert_eq!(pw_dec.blocked_indices, vec![0]);
    }
}

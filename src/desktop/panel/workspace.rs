use super::*;
use inv_island::{NOTE_CAP, SHELF_CAP};

impl Panel {
    pub fn pulse(&mut self, phase: u8) -> bool {
        for label in &mut self.labels {
            if label.font == Font::Symbol(Symbol::Wave(true)) {
                label.font = Font::Symbol(Symbol::Pulse(phase));
                return true;
            }
        }
        false
    }

    pub fn workspace(
        view: View<'_>,
        d: &Details<'_>,
        pinned: bool,
        artwork: Option<Artwork>,
        time: &str,
        settings_failed: bool,
        status: Option<&'static str>,
    ) -> Option<Self> {
        if matches!(view, View::Hidden | View::Complete(_)) {
            return Self::build(view, artwork, time);
        }
        if d.shelf_drag_over {
            // Keep the entire current drop surface under the cursor while dragging.
            let mut p = Self::new(
                372,
                if matches!(view, View::Expanded { .. }) {
                    198
                } else {
                    60
                },
            );
            let y = (p.size.height - 42) / 2;
            p.label(Bounds(30, y + 5, 32, 32), "", Font::Symbol(Symbol::Shelf));
            p.label(
                Bounds(78, y, 267, 22),
                "Drop a file on the shelf",
                Font::Title,
            );
            p.label(
                Bounds(78, y + 23, 267, 18),
                "One local file · Original stays in place",
                Font::Muted,
            );
            return Some(p);
        }
        if pinned && matches!(view, View::Expanded { .. }) {
            return match d.card {
                Card::Shelf => Some(Self::shelf(d, status)),
                Card::Note => Some(Self::notes(d, status)),
                card => Self::build_with(view, None, artwork, time, Some((card, settings_failed))),
            };
        }
        if d.media_pulse
            && let View::Music(m) | View::MusicAndFocus(m, _) = view
        {
            let mut p = Self::new(320, 60);
            p.artwork = artwork;
            let x = if p.artwork.is_some() {
                p.artwork_bounds = Some(Bounds(12, 8, 44, 44));
                68
            } else {
                20
            };
            let playing = m.playback == Playback::Playing;
            p.label(Bounds(x, 8, 253 - x, 23), &m.title, Font::Title);
            p.label(
                Bounds(x, 33, 18, 16),
                "",
                Font::Symbol(Symbol::Wave(playing)),
            );
            let status = if playing { "Playing" } else { "Paused" };
            let detail = if let View::MusicAndFocus(_, timer) = view {
                format!("{status}  ·  Focus {}", digits(timer))
            } else if let Some(artist) = &m.artist {
                format!("{status}  ·  {artist}")
            } else {
                status.into()
            };
            p.label(Bounds(x + 24, 30, 245 - x, 22), detail, Font::Muted);
            p.media_button(Bounds(264, 10, 40, 40), m, toggle(m));
            return Some(p);
        }
        let mut panel = Self::build(view, artwork, time)?;
        if matches!(
            view,
            View::Idle | View::Music(_) | View::MusicAndFocus(..) | View::Focus(_)
        ) {
            for (card, show) in [
                (Card::Shelf, !d.shelf.is_empty()),
                (Card::Note, !d.note.is_empty()),
            ] {
                if show {
                    let height = panel.size.height;
                    panel.button(
                        Bounds(panel.size.width - 2, (height - 22) / 2, 49, 22),
                        Action::Jump(card),
                        true,
                    );
                    panel.size.width += 52;
                }
            }
        }
        Some(panel)
    }

    pub(super) fn shelf(d: &Details<'_>, status: Option<&str>) -> Self {
        let n = d.shelf.len();
        let rows = n.div_ceil(2) as i32;
        let mut p = Self::new(372, if n == 0 { 112 } else { 50 + 26 * rows });
        p.label(Bounds(18, 14, 20, 20), "", Font::Symbol(Symbol::Shelf));
        p.label(
            Bounds(46, 11, 120, 25),
            format!("Shelf  {n}/{SHELF_CAP}"),
            Font::Title,
        );
        p.button(Bounds(174, 10, 89, 27), Action::ShelfPaste, n < SHELF_CAP);
        p.button(Bounds(269, 10, 87, 27), Action::ShelfClear, n > 0);
        if n == 0 {
            p.label(
                Bounds(23, 47, 333, 24),
                "Drag a file onto the island",
                Font::Body,
            );
            p.label(
                Bounds(23, 71, 333, 20),
                "Or copy a file in Explorer and choose Paste file",
                Font::Muted,
            );
        }
        for (i, item) in d.shelf.iter().enumerate() {
            let x = 16 + (i as i32 % 2) * 174;
            let y = 43 + (i as i32 / 2) * 26;
            let width = if n == 1 { 310 } else { 140 };
            p.button(
                Bounds(x, y, width, 24),
                Action::ShelfReveal(i as u8, d.shelf_revision),
                true,
            );
            let title = if n == 1 {
                format!("{}  ·  {}", item.name, format_bytes(item.size_bytes))
            } else {
                item.name.clone()
            };
            p.label(Bounds(x + 12, y, width - 23, 24), title, Font::Muted);
            p.button(
                Bounds(x + width + 3, y, 24, 24),
                Action::ShelfRemove(i as u8, d.shelf_revision),
                true,
            );
        }
        if let Some(msg) = status {
            if n == 0 {
                p.labels.pop();
                p.label(Bounds(23, 71, 333, 20), msg, Font::Muted);
            } else {
                p.label(Bounds(45, 12, 126, 22), msg, Font::Caption);
                p.labels.remove(1);
            }
        }
        p.card_footer(Card::Shelf);
        p
    }

    pub(super) fn notes(d: &Details<'_>, status: Option<&str>) -> Self {
        let mut p = Self::new(372, 146);
        p.label(Bounds(21, 11, 96, 24), "Quick note", Font::Title);
        let hint = status.unwrap_or(if d.note.len() == NOTE_CAP {
            "Note full"
        } else if d.note_editing {
            "Esc to finish"
        } else {
            "Clears on lock"
        });
        p.label(Bounds(131, 12, 216, 22), hint, Font::Muted);
        let (lines, hidden) = note_lines(d.note, d.note_editing.then_some(d.caret));
        let h = 16 + 17 * lines.len().max(2) as i32;
        p.button(Bounds(16, 40, 340, h), Action::NoteEditFocus, true);
        if d.note.is_empty() && !d.note_editing {
            p.label(Bounds(32, 48, 300, 25), "Click here to write…", Font::Muted);
        } else {
            for (i, line) in lines.iter().enumerate() {
                p.label(
                    Bounds(31, 47 + 17 * i as i32, 309, 18),
                    line,
                    Font::NoteBody,
                );
            }
        }
        let y = 48 + h;
        p.button(Bounds(17, y, 72, 26), Action::NotePaste, true);
        p.button(Bounds(94, y, 72, 26), Action::NoteCopy, !d.note.is_empty());
        p.button(
            Bounds(171, y, 72, 26),
            Action::NoteClear,
            !d.note.is_empty(),
        );
        p.label(
            Bounds(257, y, 98, 26),
            if hidden {
                "More lines".into()
            } else {
                format!("{} / {NOTE_CAP} B", d.note.len())
            },
            Font::Caption,
        );
        p.size.height = y + 34;
        p.card_footer(Card::Note);
        p
    }
}

// Keep the caret in view without drawing private text outside the pad. The
// budget allows for wide glyphs and surrogate pairs at all supported DPIs.
fn note_lines(text: &str, caret: Option<usize>) -> (Vec<String>, bool) {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut width = 0;
    let mut row = 0;
    for (i, c) in text.char_indices() {
        let w = match c {
            'i' | 'l' | ' ' | '.' | ',' => 4,
            'a'..='z' | '0'..='9' => 8,
            _ if c.is_ascii() => 12,
            _ => 16,
        };
        if width + w > 292 || c == '\n' {
            if c == '\n' && caret == Some(i) {
                row = lines.len();
                line.push('│');
            }
            lines.push(std::mem::take(&mut line));
            width = 0;
            if c == '\n' {
                continue;
            }
        }
        if caret == Some(i) {
            row = lines.len();
            line.push('│');
        }
        line.push(c);
        width += w;
    }
    if caret == Some(text.len()) {
        row = lines.len();
        line.push('│');
    }
    lines.push(line);
    let hidden = lines.len() > 3;
    (
        lines
            .into_iter()
            .skip(row.saturating_sub(2))
            .take(3)
            .collect(),
        hidden,
    )
}

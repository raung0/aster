//! On-screen keyboard layout, editing, and directional focus handling.

use super::*;

impl App {
    /// Lay out the keyboard against the bottom edge and apply its slide offset.
    pub(super) fn keyboard_area(&self, r: Rect, s: f32) -> Rect {
        let width = (900. * s).min(r.width() * 0.88);
        let row_height = (58. * s).min(r.height() * 0.075);
        let height = row_height * 5. + 7. * s;
        let center_y = r.bottom() - height / 2. - 16. * s
            + (1. - self.keyboard_state.slide.value.clamp(0., 1.)) * (height + 30. * s);
        Rect::from_center_size(pos2(r.center().x, center_y), vec2(width, height))
    }

    pub(super) fn keyboard(&mut self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        if !self.keyboard_state.visible && self.keyboard_state.slide.value <= 0.001 {
            return Action::None;
        }
        let area = self.keyboard_area(r, s);
        let gap = 7. * s;
        let rowh = (area.height() - gap) / 5.;
        p.rect_filled(area.expand(10. * s), 16. * s, Color32::from_rgb(13, 13, 15));
        let shifted = self.keyboard_state.shift;
        let letters = if self.keyboard_state.symbols {
            if shifted {
                ["€£¥¢©®™°µ§", "…–—«»‘’“”", "×÷±≠≤≥∞"]
            } else {
                ["!@#$%^&*()", "[]{}<>\\|_", "+=/:;?-"]
            }
        } else {
            ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
        };
        let mut rows: Vec<Vec<(String, f32)>> = vec![];
        let chars = |line: &str| -> Vec<(String, f32)> {
            line.chars()
                .map(|c| {
                    (
                        if !self.keyboard_state.symbols && (shifted || self.keyboard_state.caps) {
                            c.to_uppercase().collect()
                        } else {
                            c.to_string()
                        },
                        1.,
                    )
                })
                .collect()
        };
        let mut numbers = chars(if shifted && !self.keyboard_state.symbols {
            "!@#$%^&*()~"
        } else {
            "1234567890`"
        });
        numbers.push(("⌫".into(), 1.));
        rows.push(numbers);
        let mut q = chars(letters[0]);
        q.insert(0, ("symbols".into(), 0.75));
        q.push((
            if shifted || self.keyboard_state.symbols {
                "'"
            } else {
                "@"
            }
            .into(),
            1.25,
        ));
        rows.push(q);
        let mut home = chars(letters[1]);
        home.insert(
            0,
            (
                if self.keyboard_state.symbols {
                    "~"
                } else {
                    ";"
                }
                .into(),
                1.25,
            ),
        );
        home.push(("done".into(), 1.75));
        rows.push(home);
        let mut lower = chars(letters[2]);
        lower.insert(0, ("shift".into(), 1.75));
        lower.extend([
            (",".into(), 1.),
            (".".into(), 1.),
            (
                if self.keyboard_state.symbols && !shifted {
                    "\""
                } else {
                    "/"
                }
                .into(),
                1.25,
            ),
        ]);
        rows.push(lower);
        rows.push(vec![
            ("clear".into(), 1.5),
            ("←".into(), 1.5),
            ("space".into(), 6.),
            ("→".into(), 1.5),
            ("close".into(), 1.5),
        ]);
        // Every row occupies twelve units, including gaps, so widths stay aligned.
        let pitch = area.width() / 12.;
        let mut a = Action::None;
        // While editing, only keyboard keys participate in directional focus.
        if self.keyboard_state.visible {
            ui.ctx().data_mut(|d| {
                let f = d.get_temp_mut_or_default::<GestureFocus>(GestureFocus::id());
                f.targets.clear();
            });
        }
        for (i, line) in rows.iter().enumerate() {
            let mut x = area.left();
            for (j, (key, units)) in line.iter().enumerate() {
                let key = &key.as_str();
                let w = pitch * *units;
                let rr = Rect::from_min_size(
                    pos2(x + gap / 2., area.top() + gap / 2. + i as f32 * rowh),
                    vec2(w - gap, rowh - gap),
                );
                let caption = match *key {
                    "shift" if self.keyboard_state.caps => "CAPS",
                    "shift" if self.keyboard_state.shift => "shift •",
                    "shift" => "shift",
                    "symbols" if self.keyboard_state.symbols => "ABC",
                    "symbols" => "#+=",
                    "←" => "left",
                    "→" => "right",
                    "⌫" => "delete",
                    _ => key,
                };
                let activated =
                    keyboard_key(ui, p, rr, caption, ("keyboard", i, j), s, *key == "done");
                // Match the hold popup's first alternative, including the active case/layer.
                let hint = match *key {
                    "shift" => Some("caps".to_owned()),
                    "⌫" => None,
                    _ => keyboard_alternates(key).into_iter().next(),
                };
                if let Some(hint) = hint {
                    let focused = ui.ctx().data_mut(|d| {
                        let f = d.get_temp_mut_or_default::<GestureFocus>(GestureFocus::id());
                        f.enabled && f.selected == Some(ui.id().with(("keyboard", i, j)))
                    });
                    p.text(
                        rr.right_top() + vec2(-5. * s, 3. * s),
                        Align2::RIGHT_TOP,
                        hint,
                        FontId::proportional(10. * s),
                        Color32::from_gray(if focused { 85 } else { 145 }),
                    );
                }
                if self.keyboard_state.visible
                    && activated
                    && self.keyboard_state.alternatives.is_empty()
                {
                    self.keyboard_state.alternatives_anchor = Some(rr);
                    self.keyboard_state.held_key = Some(((*key).to_owned(), self.clock));
                    self.keyboard_state.repeat_at = self.clock + 0.45;
                    if *key == "⌫" {
                        a = Action::Key((*key).to_owned());
                    }
                }
                x += w;
            }
        }
        if !self.keyboard_state.visible {
            return Action::None;
        }
        let down = ui
            .ctx()
            .input(|i| i.pointer.primary_down() || i.key_down(Key::Enter));
        if let Some((key, started)) = self.keyboard_state.held_key.clone() {
            if down {
                if key == "⌫" && self.clock >= self.keyboard_state.repeat_at {
                    a = Action::Key(key.clone());
                    self.keyboard_state.repeat_at = self.clock + 0.07;
                } else if self.clock - started >= 0.45
                    && self.keyboard_state.alternatives.is_empty()
                {
                    if key == "shift" {
                        a = Action::Key("caps".into());
                        self.keyboard_state.held_key = None;
                    } else {
                        self.keyboard_state.alternatives = keyboard_alternates(&key);
                        if !self.keyboard_state.alternatives.is_empty() {
                            ui.ctx().data_mut(|d| {
                                let f =
                                    d.get_temp_mut_or_default::<GestureFocus>(GestureFocus::id());
                                f.selected = None;
                                f.keyboard_point = None;
                            });
                        }
                    }
                }
                ui.ctx().request_repaint();
            } else {
                self.keyboard_state.held_key = None;
                if key != "⌫" && self.keyboard_state.alternatives.is_empty() {
                    a = Action::Key(key);
                }
            }
        }
        if !self.keyboard_state.alternatives.is_empty() {
            ui.ctx().data_mut(|d| {
                let f = d.get_temp_mut_or_default::<GestureFocus>(GestureFocus::id());
                f.targets.clear();
            });
            let choices = self.keyboard_state.alternatives.clone();
            let w = (55. * s).min(area.width() / choices.len() as f32);
            let anchor = self.keyboard_state.alternatives_anchor.unwrap_or(area);
            let popup_width = w * choices.len() as f32;
            let x = (anchor.center().x - popup_width / 2.)
                .clamp(area.left(), area.right() - popup_width);
            let y = (anchor.top() - 50. * s).max(r.top() + 6. * s);
            let popup = Rect::from_min_size(pos2(x, y), vec2(popup_width, 44. * s));
            p.rect_filled(popup.expand(5. * s), 10. * s, Color32::from_rgb(13, 13, 15));
            for (i, choice) in choices.iter().enumerate() {
                let rr = Rect::from_min_size(pos2(x + i as f32 * w, y), vec2(w - 2. * s, 44. * s));
                if keyboard_key(ui, p, rr, choice, ("keyboard-alternative", i), s, false) {
                    a = Action::Key(choice.clone());
                    self.keyboard_state.alternatives.clear();
                    self.keyboard_state.held_key = None;
                    self.keyboard_state.alternatives_anchor = None;
                    ui.ctx().data_mut(|d| {
                        let f = d.get_temp_mut_or_default::<GestureFocus>(GestureFocus::id());
                        f.keyboard_point = Some(anchor.center());
                        f.selected = None;
                    });
                }
            }
        }
        a
    }
}

/// Return the hold-popup alternatives for a key in its current case layer.
fn keyboard_alternates(key: &str) -> Vec<String> {
    let lower = key.to_lowercase();
    let values = match lower.as_str() {
        "q" => "!@",
        "w" => "@#",
        "e" => "#éèêëē€",
        "r" => "$®",
        "t" => "%™",
        "y" => "^ýÿ",
        "u" => "&úùûüū",
        "i" => "*íìîïī",
        "o" => "(óòôöõ",
        "p" => ")π",
        "a" => "[áàâäãå",
        "s" => "]ßśš",
        "d" => "{ðď",
        "f" => "}ƒ",
        "g" => "<ğ",
        "h" => ">ħ",
        "j" => "\\ĵ",
        "k" => "|ķ",
        "l" => "_ł",
        "z" => "+žźż",
        "x" => "=×÷",
        "c" => "/çćč",
        "v" => ":√",
        "b" => ";\\",
        "n" => "!ñń",
        "m" => "?µ",
        "1" => "!¹½",
        "2" => "@²⅔",
        "3" => "#³¾",
        "4" => "$€£¥",
        "5" => "%‰",
        "6" => "^ˆ",
        "7" => "&§",
        "8" => "*×",
        "9" => "([<{",
        "0" => ")]}>°",
        "`" => "~'\"",
        "@" => "#©®™",
        "/" => "\\|",
        "." => ",:;…",
        "!" => "¡",
        "?" => "¿",
        "-" => "_–—",
        "'" => "‘’",
        _ => "",
    };
    values
        .chars()
        .map(|c| {
            if key != lower {
                c.to_uppercase().collect::<String>()
            } else {
                c.to_string()
            }
        })
        .filter(|v| v != key)
        .collect()
}

impl App {
    /// Clear transient keyboard modes and any held-key popup state.
    pub(super) fn reset_keyboard(&mut self) {
        self.keyboard_state.shift = false;
        self.keyboard_state.caps = false;
        self.keyboard_state.symbols = false;
        self.keyboard_state.caret = usize::MAX;
        self.keyboard_state.held_key = None;
        self.keyboard_state.alternatives.clear();
        self.keyboard_state.alternatives_anchor = None;
    }
    /// Apply a keyboard action at the current character-based caret position.
    pub(super) fn keyboard_text(&mut self, s: &str) {
        match s {
            "shift" => {
                self.keyboard_state.shift = !self.keyboard_state.shift;
                return;
            }
            "caps" => {
                self.keyboard_state.caps = !self.keyboard_state.caps;
                self.keyboard_state.shift = false;
                return;
            }
            "symbols" => {
                self.keyboard_state.symbols = !self.keyboard_state.symbols;
                self.keyboard_state.shift = false;
                return;
            }
            "done" | "close" => {
                self.keyboard_state.visible = false;
                self.reset_keyboard();
                return;
            }
            _ => {}
        }
        let dest = match self.keyboard_state.field {
            #[cfg(any(not(target_arch = "wasm32"), feature = "webos"))]
            Field::Server => &mut self.server,
            Field::Username => &mut self.username,
            Field::Password => &mut self.password,
            Field::Search => &mut self.query,
            Field::Test => &mut self.keyboard_state.test_text,
        };
        let mut chars: Vec<char> = dest.chars().collect();
        let mut at = self.keyboard_state.caret.min(chars.len());
        match s {
            "⌫" => {
                if at > 0 {
                    at -= 1;
                    chars.remove(at);
                }
            }
            "←" => at = at.saturating_sub(1),
            "→" => at = (at + 1).min(chars.len()),
            "clear" => {
                chars.clear();
                at = 0;
            }
            _ => {
                let value = if s == "space" { " " } else { s };
                chars.splice(at..at, value.chars());
                at += value.chars().count();
                self.keyboard_state.shift = false;
            }
        }
        *dest = chars.into_iter().collect();
        self.keyboard_state.caret = at;
        if self.keyboard_state.field == Field::Search {
            self.rebuild();
        }
    }
}

/// Persistent visual and editing state for the on-screen keyboard.
pub(super) struct KeyboardState {
    pub(super) visible: bool,
    pub(super) field: Field,
    pub(super) slide: Spring,
    pub(super) shift: bool,
    pub(super) caps: bool,
    pub(super) symbols: bool,
    pub(super) caret: usize,
    pub(super) test_text: String,
    pub(super) held_key: Option<(String, f32)>,
    pub(super) alternatives: Vec<String>,
    pub(super) alternatives_anchor: Option<Rect>,
    pub(super) repeat_at: f32,
}

impl Default for KeyboardState {
    fn default() -> Self {
        Self {
            visible: false,
            #[cfg(all(target_arch = "wasm32", not(feature = "webos")))]
            field: Field::Username,
            #[cfg(any(not(target_arch = "wasm32"), feature = "webos"))]
            field: Field::Server,
            slide: Spring::new(0.),
            shift: false,
            caps: false,
            symbols: false,
            caret: usize::MAX,
            test_text: String::new(),
            held_key: None,
            alternatives: Vec::new(),
            alternatives_anchor: None,
            repeat_at: 0.,
        }
    }
}

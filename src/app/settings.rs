use super::*;

impl App {
    fn save_languages(&mut self) {
        let result = platform::save("language-priorities.json", &self.language_priorities);
        if let Err(e) = result {
            self.notify(e);
        }
    }
    pub(super) fn close_language_menu(&mut self) {
        if self.language_remove {
            self.language_remove = false;
            self.language_index = self.language_focus[self.language_menu.unwrap_or(false) as usize];
        } else if self.language_add {
            self.language_add = false;
            self.language_index = self.language_focus[self.language_menu.unwrap_or(false) as usize];
        } else {
            if let Some(sub) = self.language_menu.take() {
                self.language_focus[sub as usize] = self.language_index;
            }
        }
        self.language_hold = None;
        self.language_drag = false;
        self.language_delta = 0.;
    }
    pub(super) fn language_choices(&self, sub: bool) -> Vec<String> {
        let mut codes: Vec<String> = "ara bul ces chi dan deu dut ell eng fin fra heb hin hun ind ita jpn kor nor pol por ron rus spa swe tha tur ukr vie".split_whitespace().map(str::to_owned).collect();
        if sub {
            codes.insert(0, "no".into());
        }
        codes.retain(|c| !self.language_priorities[sub as usize].contains(c));
        codes
    }
    pub(super) fn open_language_child(&mut self, sub: bool) {
        let k = sub as usize;
        self.language_focus[k] = self.language_index;
        self.language_add = self.language_index == self.language_priorities[k].len();
        self.language_remove = !self.language_add;
        self.language_index = 0;
        self.language_parent_scroll.target = self.language_focus[k] as f32;
        self.language_scroll.set(0.);
        self.language_hold = None;
        self.language_drag = false;
        self.language_delta = 0.;
    }
    pub(super) fn language_input(&mut self, ctx: &Context, pan: f32) {
        let Some(sub) = self.language_menu else {
            return;
        };
        let k = sub as usize;
        let (pressed, held, released, enter, up, down, now) = ctx.input(|i| {
            (
                i.pointer.button_pressed(PointerButton::Primary),
                i.pointer.button_down(PointerButton::Primary),
                i.pointer.button_released(PointerButton::Primary),
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.time,
            )
        });
        let n = self.language_priorities[k].len();
        if pressed {
            self.language_hold = Some(now);
            self.language_drag = false;
        }
        if held
            && !self.language_add
            && !self.language_remove
            && self.language_index < n
            && self.language_hold.is_some_and(|t| now - t >= 0.25)
        {
            self.language_drag = true;
        }
        self.language_delta += pan
            + if up {
                -35.
            } else if down {
                35.
            } else {
                0.
            };
        let count = if self.language_remove {
            2
        } else if self.language_add {
            self.language_choices(sub).len() + 1
        } else {
            n + 1
        };
        if self.language_delta.abs() >= 30. {
            let dir = self.language_delta.signum() as isize;
            self.language_delta = 0.;
            let max = if self.language_drag {
                n.saturating_sub(1)
            } else {
                count.saturating_sub(1)
            };
            let next = (self.language_index as isize + dir).clamp(0, max as isize) as usize;
            if self.language_drag && next != self.language_index {
                self.language_priorities[k].swap(self.language_index, next);
                self.save_languages();
            }
            self.language_index = next;
        }
        if enter || (released && self.language_hold.is_some() && !self.language_drag) {
            if self.language_remove {
                let old = self.language_focus[k];
                if self.language_index == 0 && old < n {
                    self.language_priorities[k].remove(old);
                    self.save_languages();
                }
                self.language_remove = false;
                self.language_index = old.min(self.language_priorities[k].len());
            } else if self.language_add {
                if let Some(code) = self.language_choices(sub).get(self.language_index).cloned() {
                    self.language_priorities[k].push(code);
                    self.save_languages();
                }
                self.language_add = false;
                self.language_index = self.language_priorities[k].len().saturating_sub(1);
            } else {
                self.open_language_child(sub);
            }
        }
        if released {
            self.language_hold = None;
            self.language_drag = false;
        }
        if self.language_add || self.language_remove {
            self.language_scroll.target = self.language_index as f32;
        } else {
            self.language_parent_scroll.target = self.language_index as f32;
        }
    }
    pub(super) fn language_label(code: &str) -> &str {
        match code {
            "no" => "off",
            "eng" => "English",
            "jpn" => "Japanese",
            "ron" => "Romanian",
            "fra" => "French",
            "deu" => "German",
            "spa" => "Spanish",
            "ita" => "Italian",
            "kor" => "Korean",
            "chi" => "Chinese",
            "rus" => "Russian",
            _ => code,
        }
    }
    pub(super) fn language_rows(&self, sub: bool) -> Vec<String> {
        let mut rows = self.language_priorities[sub as usize].clone();
        rows.push("add language".into());
        rows
    }
    pub(super) fn language_child_rows(&self, sub: bool) -> Vec<String> {
        if self.language_remove {
            vec!["remove".into(), "cancel".into()]
        } else {
            let mut rows = self.language_choices(sub);
            rows.push("cancel".into());
            rows
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn language_ui(
        &self,
        p: &Painter,
        r: Rect,
        s: f32,
        rows: &[String],
        scroll: f32,
        index: usize,
        active: bool,
        dim: f32,
    ) {
        let y = r.center().y - scroll * MENU_ROW_HEIGHT * s;
        for (i, code) in rows.iter().enumerate() {
            let focused = i == index;
            label(
                p,
                pos2(r.left(), y + i as f32 * MENU_ROW_HEIGHT * s),
                Self::language_label(code),
                MENU_FONT_SIZE * s,
                dim * if focused { 1. } else { 0.65 },
                focused && active,
            );
        }
    }
    pub(super) fn settings(&mut self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        let x = r.left();
        let y = r.center().y - (self.settings_scroll.value + 0.5) * MENU_ROW_HEIGHT * s;
        if self.page == Page::Settings {
            ui.ctx().data_mut(|d| {
                let f = d.get_temp_mut_or_default::<GestureFocus>(GestureFocus::id());
                if f.selected.is_none() {
                    f.selected = self.settings_selection;
                }
            });
        }
        let selected = if self.page == Page::Settings {
            ui.ctx()
                .data(|d| d.get_temp::<GestureFocus>(GestureFocus::id()))
                .and_then(|f| f.selected)
        } else {
            self.settings_selection
        };
        self.settings_scroll.target = (1usize..if cfg!(debug_assertions) { 9 } else { 8 })
            .find(|i| selected == Some(ui.id().with(("settings", *i))))
            .unwrap_or(1) as f32;
        let mut a = Action::None;
        for (i, (text, act)) in [
            (format!("server: {}", self.server), Action::None),
            (
                format!(
                    "background trailers: {}",
                    if self.autoplay_trailer { "on" } else { "off" }
                ),
                Action::TrailerToggle,
            ),
            (
                format!(
                    "invert grid movement: {}",
                    if self.invert_grid_pan { "on" } else { "off" }
                ),
                Action::InvertGridPan,
            ),
            ("preferred audio".into(), Action::LanguageMenu(false)),
            ("preferred subtitles".into(), Action::LanguageMenu(true)),
            ("toggle fullscreen".into(), Action::ToggleFull),
            ("quit aster".into(), Action::Quit),
            ("sign out".into(), Action::Logout),
            ("developer options".into(), Action::Developer),
        ]
        .into_iter()
        .enumerate()
        {
            if i == 8 && !cfg!(debug_assertions) {
                continue;
            }
            let rr = Rect::from_min_size(
                pos2(x, y + i as f32 * MENU_ROW_HEIGHT * s),
                vec2(r.width().max(1.), MENU_ROW_HEIGHT * s),
            );
            if self.page == Page::Settings && self.language_menu.is_none() && i != 0 {
                if row(
                    ui,
                    p,
                    rr,
                    &text,
                    MENU_FONT_SIZE * s,
                    false,
                    ("settings", i),
                    1.,
                ) {
                    a = act;
                }
            } else {
                label(
                    p,
                    rr.left_center(),
                    &text,
                    MENU_FONT_SIZE * s,
                    0.78 - 0.43 * self.language_slide.value.clamp(0., 1.),
                    false,
                );
            }
        }
        if self.page == Page::Settings {
            self.settings_selection = ui
                .ctx()
                .data(|d| d.get_temp::<GestureFocus>(GestureFocus::id()))
                .and_then(|f| f.selected);
        }
        a
    }
}

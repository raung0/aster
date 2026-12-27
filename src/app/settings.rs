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
    pub(super) fn settings_column(
        &self,
        p: &Painter,
        r: Rect,
        s: f32,
        rows: impl Iterator<Item = impl AsRef<str>>,
        scroll: f32,
        index: usize,
        active: bool,
        dim: f32,
    ) {
        let clip = p.clip_rect().intersect(Rect::from_min_max(
            pos2(p.clip_rect().left(), r.top()),
            pos2(p.clip_rect().right(), r.bottom()),
        ));
        if !clip.is_positive() {
            return;
        }
        let painter = p.with_clip_rect(clip);
        let y = r.center().y - scroll * MENU_ROW_HEIGHT * s;
        for (i, text) in rows.enumerate() {
            let focused = i == index;
            label(
                &painter,
                pos2(r.left(), y + i as f32 * MENU_ROW_HEIGHT * s),
                text.as_ref(),
                MENU_FONT_SIZE * s,
                dim * if focused { 1. } else { 0.65 },
                focused && active,
            );
        }
    }
    pub(super) fn settings(&mut self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        let clip = p.clip_rect().intersect(r);
        if !clip.is_positive() {
            return Action::None;
        }
        let painter = p.with_clip_rect(clip);
        let p = &painter;
        let x = r.left();
        let y = r.center().y - (self.settings_scroll.value + 0.5) * MENU_ROW_HEIGHT * s;
        let settings_active = self.page == Page::Settings
            && !self.controller_open
            && !self.developer_open
            && self.language_menu.is_none();
        if settings_active {
            ui.ctx().data_mut(|d| {
                let f = d.get_temp_mut_or_default::<GestureFocus>(GestureFocus::id());
                if f.selected.is_none() {
                    f.selected = self.settings_selection;
                }
            });
        }
        let selected = if settings_active {
            ui.ctx()
                .data(|d| d.get_temp::<GestureFocus>(GestureFocus::id()))
                .and_then(|f| f.selected)
        } else {
            self.settings_selection
        };
        let rows = [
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
            #[cfg(not(target_arch = "wasm32"))]
            ("controller".into(), Action::Controller),
            ("toggle fullscreen".into(), Action::ToggleFull),
            ("quit aster".into(), Action::Quit),
            ("sign out".into(), Action::Logout),
            ("developer options".into(), Action::Developer),
        ];
        let row_count = rows.len() - usize::from(!cfg!(debug_assertions));
        self.settings_scroll.target = (1..row_count)
            .find(|i| selected == Some(ui.id().with(("settings", *i))))
            .unwrap_or(1) as f32;
        let mut a = Action::None;
        for (i, (text, act)) in rows.into_iter().take(row_count).enumerate() {
            let rr = Rect::from_min_size(
                pos2(x, y + i as f32 * MENU_ROW_HEIGHT * s),
                vec2(r.width().max(1.), MENU_ROW_HEIGHT * s),
            );
            if settings_active && i != 0 {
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
                let active_child = (self.controller_open || self.developer_open)
                    && selected == Some(ui.id().with(("settings", i)));
                label(
                    p,
                    rr.left_center(),
                    &text,
                    MENU_FONT_SIZE * s,
                    if active_child {
                        1.
                    } else {
                        0.78 - 0.43 * self.language_slide.value.clamp(0., 1.)
                    },
                    false,
                );
            }
        }
        if settings_active {
            self.settings_selection = ui
                .ctx()
                .data(|d| d.get_temp::<GestureFocus>(GestureFocus::id()))
                .and_then(|f| f.selected);
        }
        a
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl App {
    pub(super) fn load_controller_urls(&mut self) {
        self.controller_urls = match &self.phone {
            Some(phone) => match phone.urls() {
                Ok(urls) => urls,
                Err(err) => {
                    eprintln!("Could not list controller addresses: {err}");
                    vec![phone.url.clone()]
                }
            },
            None => Vec::new(),
        };
    }

    pub(super) fn open_controller(&mut self) {
        self.load_controller_urls();
        self.settings_column_kind = SettingsColumn::Controller;
        self.language_parent_scroll.set(0.);
        self.language_delta = 0.;
        self.controller_qr = None;
        self.controller_qr_slide.set(0.);
        self.controller_selected = 0;
        self.controller_open = true;
    }

    pub(super) fn open_controller_qr(&mut self, ctx: &Context, index: usize) {
        let Some(url) = self.controller_urls.get(index) else {
            return;
        };
        let code = match qrcode::QrCode::new(url.as_bytes()) {
            Ok(code) => code,
            Err(err) => {
                self.notify(format!("Could not create controller QR code: {err}"));
                return;
            }
        };
        // QR readers expect a four-module quiet zone around the symbol.
        let margin = 4;
        let width = code.width() + margin * 2;
        let mut pixels = ColorImage::new([width, width], Color32::WHITE);
        for y in 0..code.width() {
            for x in 0..code.width() {
                if code[(x, y)] == qrcode::Color::Dark {
                    pixels[(x + margin, y + margin)] = Color32::BLACK;
                }
            }
        }
        let texture = ctx.load_texture("controller-qr", pixels, TextureOptions::NEAREST);
        self.controller_qr = Some((index, texture));
        self.controller_qr_slide.target = 1.;
        self.controller_selected = index;
        ctx.request_repaint();
    }

    pub(super) fn controller_popup_open(&self) -> bool {
        self.controller_qr_slide.target > 0.
    }

    pub(super) fn animate_controller_popup(&mut self, dt: f32) {
        self.controller_qr_slide.update_slide(dt, 22.);
        if !self.controller_popup_open() && !self.controller_qr_slide.is_moving() {
            self.controller_qr = None;
        }
    }

    pub(super) fn controller_input(&mut self, ctx: &Context, pan: f32) {
        if self.controller_urls.is_empty() {
            return;
        }
        let (up, down, select) = ctx.input(|i| {
            (
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::Enter) || i.pointer.button_pressed(PointerButton::Primary),
            )
        });
        self.language_delta += pan;
        let step = i32::from(down) - i32::from(up);
        let step = if step == 0 && self.language_delta.abs() >= 30. {
            self.language_delta.signum() as i32
        } else {
            step
        };
        if step != 0 {
            self.language_delta = 0.;
            self.controller_selected = self
                .controller_selected
                .saturating_add_signed(step as isize)
                .min(self.controller_urls.len() - 1);
        }
        if select {
            self.open_controller_qr(ctx, self.controller_selected);
        }
    }

    pub(super) fn controller_rows(&self) -> impl Iterator<Item = &str> {
        self.controller_urls
            .iter()
            .map(|url| controller_ip(url))
            .chain(
                self.controller_urls
                    .is_empty()
                    .then_some("controller server unavailable"),
            )
    }

    pub(super) fn controller_popup(&self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        if let Some((index, texture)) = &self.controller_qr {
            let progress = self.controller_qr_slide.value.clamp(0., 1.);
            p.rect_filled(r, 0., black(0.9 * progress));
            let mut p = p.clone();
            p.set_opacity(progress);
            let scale = 0.9 + 0.1 * progress;
            let size = (320. * s).min(r.height() * 0.58).min(r.width() * 0.72);
            let modules = texture.size()[0] as f32;
            let ppp = ui.ctx().pixels_per_point();
            let size = ((size * ppp / modules).floor().max(1.) * modules) / ppp * scale;
            let center = r.center() - vec2(0., (35. - 12. * (1. - progress)) * s);
            let origin = center - Vec2::splat(size / 2.);
            let origin = pos2(
                (origin.x * ppp).round() / ppp,
                (origin.y * ppp).round() / ppp,
            );
            let qr = Rect::from_min_size(origin, Vec2::splat(size));
            p.image(
                texture.id(),
                qr,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
            p.text(
                pos2(r.center().x, qr.bottom() + 18. * s * scale),
                Align2::CENTER_TOP,
                &self.controller_urls[*index],
                FontId::proportional(21. * s * scale),
                Color32::WHITE,
            );
            let close = Rect::from_min_size(
                pos2(
                    r.center().x - 30. * s * scale,
                    qr.bottom() + 48. * s * scale,
                ),
                vec2(60. * s, 40. * s) * scale,
            );
            if !self.controller_popup_open() {
                label(
                    &p,
                    close.left_center(),
                    "close",
                    23. * s * scale,
                    0.78,
                    false,
                );
            } else if row(
                ui,
                &p,
                close,
                "close",
                23. * s * scale,
                false,
                "controller-qr-close",
                1.,
            ) {
                return Action::Back;
            }
        }
        Action::None
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn controller_ip(url: &str) -> &str {
    url.strip_prefix("http://")
        .and_then(|address| address.split_once(':'))
        .map_or(url, |(ip, _)| ip)
}

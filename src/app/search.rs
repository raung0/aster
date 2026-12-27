use super::{
    paint::{label_with_glow_mode, menu_list_window},
    *,
};

fn search_field_outline(p: &Painter, rr: Rect, s: f32, t: f32, focused: bool) {
    let radius = (22. * s).round().clamp(0., 255.) as u8;
    if focused {
        // Nested rounded strokes approximate a soft halo without a texture allocation.
        for i in (1..=6).rev() {
            let spread = i as f32 * s;
            p.rect_stroke(
                rr.expand(spread),
                radius.saturating_add(spread.round() as u8),
                Stroke::new(2. * s, white(t * 0.045 * (7 - i) as f32 / 6.)),
                StrokeKind::Middle,
            );
        }
    }
    p.rect_stroke(
        rr,
        radius,
        Stroke::new(1.0_f32, white(if focused { t } else { 0.65 * t })),
        StrokeKind::Inside,
    );
}

impl App {
    pub(super) fn login_ui(&self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        let x = r.left() + r.width() * 0.12;
        let y = r.top() + r.height() * 0.09;
        label_with_glow_mode(
            p,
            pos2(x, y),
            "aster",
            52. * s,
            1.,
            true,
            Id::new("login-brand-glow"),
            false,
        );
        label(
            p,
            pos2(x, y + 54. * s),
            "connect to Jellyfin",
            22. * s,
            0.65,
            false,
        );
        let w = (r.width() * 0.76).min(760. * s);
        let mut a = Action::None;
        let masked_password = "•".repeat(self.password.chars().count());
        let fields = [
            #[cfg(not(target_arch = "wasm32"))]
            (Field::Server, "server", self.server.as_str()),
            (Field::Username, "username", self.username.as_str()),
            (Field::Password, "password", masked_password.as_str()),
        ];
        let count = fields.len();
        for (i, (field, hint, value)) in fields.into_iter().enumerate() {
            let rr =
                Rect::from_min_size(pos2(x, y + 90. * s + i as f32 * 57. * s), vec2(w, 45. * s));
            let response = hit(ui, rr, ("login-field", i));
            let editing = self.keyboard_state.visible && self.keyboard_state.field == field;
            search_field_outline(p, rr, s, 1., response.hovered() || editing);
            let clip = p.with_clip_rect(rr.shrink(8.));
            let origin = rr.left_center() + vec2(18. * s, 0.);
            if value.is_empty() {
                let hint_offset = if editing { 4. * s } else { 0. };
                input_text(
                    &clip,
                    origin + vec2(hint_offset, 0.),
                    hint,
                    22. * s,
                    0.6,
                    None,
                );
            }
            input_text(
                &clip,
                origin,
                value,
                22. * s,
                1.,
                editing.then_some(self.keyboard_state.caret),
            );
            if response.clicked() {
                a = Action::Field(field);
            }
        }
        let login = Rect::from_min_size(
            pos2(x, y + (90. + count as f32 * 57.) * s),
            vec2(230. * s, MENU_ROW_HEIGHT * s),
        );
        if row(
            ui,
            p,
            login,
            if self.busy { "logging in…" } else { "login" },
            MENU_FONT_SIZE * s,
            false,
            "login",
            1.,
        ) && !self.busy
        {
            a = Action::Login;
        }
        a
    }
    pub(super) fn filter_ui(&mut self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        let t = self.sheet.value.clamp(0., 1.);
        let y = r.top() + (1. - t) * r.height();
        p.rect_filled(r, 0., black(0.72 * t));
        let mut a = Action::None;
        for (i, (f, name)) in [
            (Filter::Search, "search"),
            (Filter::Genres, "genres"),
            (Filter::Lists, "my lists"),
        ]
        .into_iter()
        .enumerate()
        {
            let rr = Rect::from_min_size(
                pos2(r.left() + 34. * s + i as f32 * 177. * s, y + 16. * s),
                vec2(168. * s, 57. * s),
            );
            let response = hit(ui, rr, ("tab", i));
            let selected = self.filter == f;
            label_with_glow_mode(
                p,
                rr.left_center(),
                name,
                36. * s,
                t * if selected || response.hovered() {
                    1.
                } else {
                    0.78
                },
                selected || response.hovered(),
                ui.id().with(("tab", i)).with("row-glow"),
                !selected,
            );
            if response.clicked() {
                a = Action::FilterTab(f);
            }
        }
        let mut top = y + 92. * s;
        if !self.query.is_empty() || self.genre.is_some() || self.favorite_only {
            let rr = Rect::from_min_size(
                pos2(r.left() + 38. * s, top),
                vec2(r.width() - 76. * s, 35. * s),
            );
            if row(
                ui,
                p,
                rr,
                "clear filters",
                24. * s,
                false,
                "clear-filters",
                t,
            ) {
                a = Action::All;
            }
            top += 40. * s;
        }
        if self.filter == Filter::Search {
            let rr = Rect::from_min_size(
                pos2(r.left() + 35. * s, top),
                vec2(r.width() - 70. * s, 45. * s),
            );
            let response = hit(ui, rr, "query");
            let focused = response.hovered()
                || (self.keyboard_state.visible && self.keyboard_state.field == Field::Search);
            search_field_outline(p, rr, s, t, focused);
            let clip = p.with_clip_rect(rr.shrink(8.));
            input_text(
                &clip,
                rr.left_center() + vec2(18. * s, 0.),
                if self.query.is_empty() && !self.keyboard_state.visible {
                    "what do you want to watch?"
                } else {
                    &self.query
                },
                22. * s,
                t,
                (self.keyboard_state.visible && self.keyboard_state.field == Field::Search)
                    .then_some(self.keyboard_state.caret),
            );
            if response.clicked() {
                a = Action::Field(Field::Search);
            }
            top += 57. * s;
        }
        let bottom = (r.bottom() - 20. * s).min(self.keyboard_area(r, s).top() - 10. * s);
        let step = 31. * s;
        let count = ((bottom - top) / step).floor().max(0.) as usize;
        match self.filter {
            Filter::Search => {
                self.list_offset =
                    menu_list_window(ui, "result", self.visible.len(), count, self.list_offset);
                for (i, &j) in self
                    .visible
                    .iter()
                    .enumerate()
                    .skip(self.list_offset)
                    .take(count)
                {
                    let rr = Rect::from_min_size(
                        pos2(
                            r.left() + 38. * s,
                            top + (i - self.list_offset) as f32 * step,
                        ),
                        vec2(r.width() - 76. * s, step),
                    );
                    let clip = p.with_clip_rect(rr);
                    if row(
                        ui,
                        &clip,
                        rr,
                        &self.items[j].name,
                        22. * s,
                        false,
                        ("result", i),
                        t,
                    ) {
                        a = Action::SearchResult(i);
                    }
                }
                if self.visible.is_empty() && count > 0 {
                    label(
                        p,
                        pos2(r.left() + 38. * s, top + 15. * s),
                        "no matches",
                        21. * s,
                        0.7 * t,
                        false,
                    );
                }
            }
            Filter::Genres => {
                let mut genres = self
                    .items
                    .iter()
                    .flat_map(|x| x.genres.iter().cloned())
                    .collect::<Vec<_>>();
                genres.sort();
                genres.dedup();
                self.list_offset =
                    menu_list_window(ui, "genre", genres.len(), count, self.list_offset);
                for (i, g) in genres
                    .into_iter()
                    .enumerate()
                    .skip(self.list_offset)
                    .take(count)
                {
                    let rr = Rect::from_min_size(
                        pos2(
                            r.left() + 38. * s,
                            top + (i - self.list_offset) as f32 * step,
                        ),
                        vec2(r.width() - 76. * s, step),
                    );
                    if row(ui, p, rr, &g, 23. * s, false, ("genre", i), t) {
                        a = Action::Genre(g);
                    }
                }
            }
            Filter::Lists => {
                let mut lists = vec![
                    ("all titles".to_string(), Action::All),
                    ("favorites".to_string(), Action::FavoriteFilter),
                ];
                lists.extend(
                    self.playlists
                        .iter()
                        .cloned()
                        .map(|x| (x.name.clone(), Action::OpenList(x))),
                );
                self.list_offset =
                    menu_list_window(ui, "list", lists.len(), count, self.list_offset);
                for (i, (name, act)) in lists
                    .into_iter()
                    .enumerate()
                    .skip(self.list_offset)
                    .take(count)
                {
                    let rr = Rect::from_min_size(
                        pos2(
                            r.left() + 38. * s,
                            top + (i - self.list_offset) as f32 * step,
                        ),
                        vec2(r.width() - 76. * s, step),
                    );
                    if row(ui, p, rr, &name, 24. * s, false, ("list", i), t) {
                        a = act;
                    }
                }
            }
        }
        a
    }
}

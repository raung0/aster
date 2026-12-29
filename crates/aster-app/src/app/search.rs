//! Search and filter page rendering and interaction.

use super::{
    paint::{label_with_glow_mode, list_fade, menu_list_offset, menu_list_window},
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
        if self.quick_connect.is_some() {
            return self.quick_connect_ui(ui, p, r, s);
        }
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
            #[cfg(any(not(target_arch = "wasm32"), feature = "webos"))]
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
        let quick = Rect::from_min_size(
            pos2(x + 250. * s, y + (90. + count as f32 * 57.) * s),
            vec2(260. * s, MENU_ROW_HEIGHT * s),
        );
        if row(
            ui,
            p,
            quick,
            "quick connect",
            MENU_FONT_SIZE * s,
            false,
            "quick-connect",
            1.,
        ) {
            a = Action::QuickConnect;
        }
        a
    }

    /// Render the active quick connect login panel instead of the login form.
    pub(super) fn quick_connect_ui(&self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        let Some(qc) = &self.quick_connect else {
            return Action::None;
        };
        let x = r.left() + r.width() * 0.12;
        let y = r.top() + r.height() * 0.09;
        label(p, pos2(x, y), "quick connect", 52. * s, 1., true);
        label(
            p,
            pos2(x, y + 54. * s),
            "enter this code on your Jellyfin server",
            22. * s,
            0.65,
            false,
        );
        label(p, pos2(x, y + 120. * s), &qc.code, 72. * s, 1., false);
        label(p, pos2(x, y + 220. * s), &qc.url, 22. * s, 0.8, false);
        if let Some(texture) = &qc.qr {
            let size = (300. * s).min(r.height() * 0.45).min(r.width() * 0.35);
            let qr = Rect::from_min_size(
                pos2(r.right() - r.width() * 0.12 - size, y + 100. * s),
                Vec2::splat(size),
            );
            p.image(
                texture.id(),
                qr,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        }
        label(
            p,
            pos2(x, y + 270. * s),
            "waiting for authorization…",
            22. * s,
            0.6,
            false,
        );
        let cancel = Rect::from_min_size(
            pos2(x, y + 320. * s),
            vec2(230. * s, MENU_ROW_HEIGHT * s),
        );
        if row(
            ui,
            p,
            cancel,
            "cancel",
            MENU_FONT_SIZE * s,
            false,
            "quick-connect-cancel",
            1.,
        ) {
            return Action::Back;
        }
        Action::None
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
        // Keep filter rows above the on-screen keyboard as it slides into view.
        let bottom = (r.bottom() - 20. * s).min(self.keyboard_area(r, s).top() - 10. * s);
        let step = 31. * s;
        let count = ((bottom - top) / step).floor().max(0.) as usize;
        let list_len = match self.filter {
            Filter::Search => self.visible.len(),
            Filter::Genres => self
                .items
                .iter()
                .flat_map(|item| &item.genres)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            Filter::Lists => self.playlists.len() + 2,
        };
        let list_key = match self.filter {
            Filter::Search => "result",
            Filter::Genres => "genre",
            Filter::Lists => "list",
        };
        self.list_offset = menu_list_window(ui, list_key, list_len, count, self.list_offset);
        let last_offset = list_len.saturating_sub(count) as f32;
        let scroll_id = ui.id().with(("filter-list-scroll", list_key));
        let visual_offset = menu_list_offset(ui, scroll_id, self.list_offset);
        let viewport = Rect::from_min_max(
            pos2(r.left() + 38. * s, top),
            pos2(r.right() - 38. * s, bottom),
        );
        let draw_row = |ui: &mut Ui, index, text: &str, id, size| {
            let y = top + (index as f32 - visual_offset) * step;
            let rect =
                Rect::from_min_size(pos2(r.left() + 38. * s, y), vec2(r.width() - 76. * s, step));
            let visible = rect.intersect(viewport);
            if !visible.is_positive() {
                if index >= self.list_offset && index < self.list_offset + count {
                    let edge_y = rect.center().y.clamp(viewport.top(), viewport.bottom());
                    let target = Rect::from_center_size(
                        pos2(rect.center().x, edge_y),
                        vec2(rect.width(), 1.),
                    );
                    hit(ui, target, (id, index));
                }
                return false;
            }
            let response = hit(ui, visible, (id, index));
            let focused = response.hovered();
            let painter = p.with_clip_rect(p.clip_rect().intersect(viewport));
            list_fade(
                &painter,
                top,
                bottom,
                37. * s,
                visual_offset > 0.001,
                visual_offset < last_offset - 0.001,
                |p, opacity| {
                    label_with_glow_mode(
                        p,
                        rect.left_center(),
                        text,
                        size * s,
                        t * opacity * if focused { 1. } else { 0.78 },
                        focused,
                        ui.id().with((id, index)).with("row-glow"),
                        true,
                    );
                },
            );
            response.clicked()
        };
        // Include the logical window even when a fast series of moves takes it
        // ahead of the animated window, so selected rows retain focus targets.
        let first = (visual_offset.floor().max(0.) as usize).min(self.list_offset);
        let end = (visual_offset.ceil() as usize + count + 1).max(self.list_offset + count);
        match self.filter {
            Filter::Search => {
                for i in first..end.min(self.visible.len()) {
                    let name = &self.items[self.visible[i]].name;
                    if draw_row(ui, i, name, "result", 22.) {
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
                    .flat_map(|item| &item.genres)
                    .collect::<Vec<_>>();
                // Sorting makes duplicate genre names adjacent for deduplication.
                genres.sort_unstable();
                genres.dedup();
                for (i, genre) in genres.into_iter().enumerate().skip(first).take(end - first) {
                    if draw_row(ui, i, genre, "genre", 23.) {
                        a = Action::Genre(genre.clone());
                    }
                }
            }
            Filter::Lists => {
                let labels = ["all titles", "favorites"]
                    .into_iter()
                    .chain(self.playlists.iter().map(|item| item.name.as_str()));
                for (i, name) in labels.enumerate().skip(first).take(end - first) {
                    if draw_row(ui, i, name, "list", 24.) {
                        a = match i {
                            0 => Action::All,
                            1 => Action::FavoriteFilter,
                            _ => Action::OpenList(self.playlists[i - 2].clone()),
                        };
                    }
                }
            }
        }
        a
    }
}

use super::{
    menu::marquee_offset,
    paint::{resume_ring, watched_check},
    *,
};

fn poster_watched_check(p: &Painter, rect: Rect, item: &Item, alpha: f32) {
    if item.user_data.played {
        let size = rect.width() * 0.18;
        let center = rect.right_top() + vec2(-size * 0.7, size * 0.7);
        p.circle_filled(center, size * 0.58, black(alpha * 0.65));
        watched_check(p, center, size, alpha);
    }
}

struct GridPreview<'a> {
    items: &'a [Item],
    position: Vec2,
    loading: bool,
}

impl App {
    pub(super) fn poster(&mut self, p: &Painter, r: Rect, item: &Item, alpha: f32) {
        let texture = self.image(item, "Primary");
        Self::paint_poster(p, r, item, texture.as_ref(), alpha);
    }
    fn paint_poster(
        p: &Painter,
        r: Rect,
        item: &Item,
        texture: Option<&TextureHandle>,
        alpha: f32,
    ) {
        if let Some(texture) = texture {
            tex_cover(p, r, texture, alpha);
        } else {
            // Original, non-art placeholder; actual posters are loaded from Jellyfin.
            let seed = item
                .id
                .bytes()
                .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
            let color = Color32::from_rgb(
                28 + (seed % 38) as u8,
                29 + ((seed >> 8) % 30) as u8,
                40 + ((seed >> 16) % 31) as u8,
            );
            p.rect_filled(r, 1., color.gamma_multiply(alpha));
            gradient(p, r, black(0.), black(0.75), false);
            let clipped = p.with_clip_rect(r.shrink(5.));
            let g = clipped.layout(
                item.name.clone(),
                FontId::proportional((r.width() * 0.12).clamp(8., 22.)),
                white(alpha),
                r.width() - 12.,
            );
            clipped.galley(
                r.left_bottom() - vec2(-6., g.size().y + 8.),
                g,
                white(alpha),
            );
        }
    }
    fn detail_layout(
        &self,
        p: &Painter,
        r: Rect,
        s: f32,
        item: &Item,
    ) -> (Vec2, f32, f32, Vec<String>) {
        let labels: Vec<String> = if item.container() {
            vec![
                if item.kind == "Series" {
                    if self
                        .current_episode()
                        .is_some_and(|e| e.user_data.playback_position_ticks > 0)
                    {
                        "continue watching".into()
                    } else {
                        "start watching".into()
                    }
                } else {
                    "browse items".into()
                },
                if item.kind == "Series" {
                    "play episode from beginning".into()
                } else {
                    "browse collection".into()
                },
                if item.user_data.is_favorite {
                    "remove from favorites".into()
                } else {
                    "add to favorites".into()
                },
                "more info".into(),
                if item.user_data.played {
                    "mark unwatched".into()
                } else {
                    "mark watched".into()
                },
            ]
        } else {
            vec![
                (if item.user_data.playback_position_ticks > 0 {
                    "continue watching"
                } else {
                    "play"
                })
                .into(),
                "play from beginning".into(),
                if item.user_data.is_favorite {
                    "remove from favorites".into()
                } else {
                    "add to favorites".into()
                },
                "more info".into(),
                if item.user_data.played {
                    "mark unwatched".into()
                } else {
                    "mark watched".into()
                },
            ]
        };
        let z = self.detail_zoom.value.clamp(1., MAX_ZOOM);
        let poster = vec2(203., 301.) * s * z;
        let font = poster.y / 340.;
        let measure = |text: &str, size: f32| {
            p.layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::WHITE)
                .size()
                .x
        };
        let menu_width = labels
            .iter()
            .enumerate()
            .map(|(i, text)| measure(text, 23. * font) + if i == 0 { 32. * font } else { 0. })
            .fold(0., f32::max);
        let desired = measure(&item.name, 44. * font)
            .max(menu_width)
            .max(measure(&item.metadata(), 20. * font));
        let available = (r.width() - poster.x - 72. * s)
            .min(480. * s * z.max(1.))
            .min(r.width() * 0.60)
            .max(1.);
        let width = desired.min(available).max(menu_width.min(available));
        (poster, width, font, labels)
    }
    fn detail_shift(&self, p: &Painter, r: Rect, s: f32) -> f32 {
        self.selected.as_ref().map_or(0., |item| {
            let (_, width, _, _) = self.detail_layout(p, r, s, item);
            -(width + 24. * s) * 0.5 * self.detail.value.clamp(0., 1.)
        })
    }
    pub(super) fn grid(&mut self, _ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        self.paint_grid(p, r, s, None);
        Action::None
    }

    pub(super) fn preview_grid(&mut self, p: &Painter, r: Rect, s: f32, key: &str) {
        let cached = self.warm_libraries.get(key).cloned();
        let items = cached.as_deref().unwrap_or_default();
        let position = self
            .grid_positions
            .get(key)
            .and_then(|position| {
                let i = items.iter().position(|item| item.id == position.item_id)?;
                Some(position.resolve(i, items.len()))
            })
            .unwrap_or(Vec2::ZERO);
        self.paint_grid(
            p,
            r,
            s,
            Some(GridPreview {
                items,
                position,
                loading: cached.is_none(),
            }),
        );
    }

    fn paint_grid(&mut self, p: &Painter, r: Rect, s: f32, preview: Option<GridPreview<'_>>) {
        p.rect_filled(r, 0., Color32::BLACK);
        let n = preview
            .as_ref()
            .map_or(self.visible.len(), |preview| preview.items.len());
        let transition = if preview.is_some() {
            1.
        } else {
            ((self.clock - self.filter_started) / 0.35).clamp(0., 1.)
        };
        let blend = transition * transition * (3. - 2. * transition);
        if n == 0 && transition >= 1. {
            if preview.is_none() {
                self.filter_cards.clear();
            }
            centered(
                p,
                r,
                if preview
                    .as_ref()
                    .map_or(self.busy, |preview| preview.loading)
                {
                    "loading library…"
                } else {
                    "nothing to show"
                },
                28. * s,
                white(0.7),
            );
            return;
        }
        let (z, shift, position, detail) = if let Some(preview) = &preview {
            (1., 0., preview.position, 0.)
        } else {
            (
                self.rendered_grid_zoom(),
                self.detail_shift(p, r, s),
                vec2(self.x.value, self.y.value),
                self.detail.value,
            )
        };
        let pitch = vec2(142. * s, 210. * s) * z;
        let tile = pitch - vec2(7., 7.) * s * z;
        let center = r.center() + vec2(shift, 0.);
        let cx = position.x;
        let cy = position.y;
        let showing_detail = preview.is_none() && (detail > 0.001 || self.page == Page::Detail);
        // Bound the lattice by the viewport and the largest possible poster.
        let margin = tile * 0.74;
        let first = (r.min - center - margin) / pitch + vec2(cx, cy);
        let last = (r.max - center + margin) / pitch + vec2(cx, cy);
        let (columns, rows) = motion::dimensions(n);
        let lift_strength = ((z - 0.32) / 0.68).clamp(0., 1.);
        let mut cards = Vec::new();
        if n > 0 {
            for y in first.y.ceil() as i32..=last.y.floor() as i32 {
                let row = y.rem_euclid(rows) * columns;
                for x in first.x.ceil() as i32..=last.x.floor() as i32 {
                    let dist = vec2(x as f32 - cx, y as f32 - cy).length_sq();
                    let lift = (-dist * 2.7).exp() * lift_strength;
                    let pos = center + vec2((x as f32 - cx) * pitch.x, (y as f32 - cy) * pitch.y);
                    let rr = Rect::from_center_size(pos, tile * (1. + lift * 0.48));
                    if rr.intersects(r) {
                        let index = (row + x.rem_euclid(columns)) as usize % n;
                        cards.push((dist, rr, x, y, lift, index, None));
                    }
                }
            }
        }
        cards.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Request artwork from the center outward, then paint back to front.
        for (_, _, _, _, _, index, artwork) in &mut cards {
            let item = preview
                .as_ref()
                .map_or_else(
                    || &self.items[self.visible[*index]],
                    |preview| &preview.items[*index],
                )
                .clone();
            let texture = self.image(&item, "Primary");
            *artwork = Some((item, texture));
        }
        let mut rendered = if preview.is_none() {
            std::mem::take(&mut self.filter_cards)
        } else {
            Vec::new()
        };
        rendered.clear();
        let mut previous = if transition < 1. {
            self.filter_from_cards.clone()
        } else {
            Vec::new()
        };
        for (_, mut rr, x, y, lift, _, artwork) in cards.into_iter().rev() {
            if showing_detail
                && self.selected.is_some()
                && x == cx.round() as i32
                && y == cy.round() as i32
            {
                continue;
            }
            let (item, texture) = artwork.unwrap();
            let mut opacity = 1.;
            if transition < 1. {
                let nearest = previous
                    .iter()
                    .enumerate()
                    .filter(|(_, (old, _, _))| old.id == item.id)
                    .min_by(|(_, a), (_, b)| {
                        a.1.center()
                            .distance_sq(rr.center())
                            .total_cmp(&b.1.center().distance_sq(rr.center()))
                    })
                    .map(|(i, _)| i);
                if let Some(i) = nearest {
                    let (_, old, alpha) = previous.swap_remove(i);
                    rr = Rect::from_min_max(
                        old.min.lerp(rr.min, blend),
                        old.max.lerp(rr.max, blend),
                    );
                    opacity = alpha + (1. - alpha) * blend;
                } else {
                    opacity = blend;
                }
            }
            if lift > 0.1 {
                let shadow = epaint::Shadow {
                    offset: [0, (5. * s * lift).round().clamp(0., 127.) as i8],
                    blur: (24. * s * lift).round().clamp(1., 255.) as u8,
                    spread: 0,
                    color: black(0.75 * lift * opacity),
                };
                p.add(shadow.as_shape(rr, 0.));
            }
            Self::paint_poster(
                p,
                rr,
                &item,
                texture.as_ref(),
                (0.65 + 0.35 * lift) * (1. - detail * 0.35) * opacity,
            );
            poster_watched_check(
                p,
                rr,
                &item,
                (0.65 + 0.35 * lift) * (1. - detail * 0.35) * opacity,
            );
            if preview.is_none() {
                rendered.push((item, rr, opacity));
            }
        }
        for (item, rect, alpha) in previous {
            let alpha = alpha * (1. - blend);
            self.poster(p, rect, &item, alpha * 0.65);
            poster_watched_check(p, rect, &item, alpha * 0.65);
            rendered.push((item, rect, alpha));
        }
        if preview.is_none() {
            self.filter_cards = rendered;
            if transition >= 1. {
                self.filter_from_cards.clear();
            }
        }
        if showing_detail {
            p.rect_filled(r, 0., black(detail * 0.48));
        }
    }
    pub(super) fn detail_panel(&mut self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        let Some(item) = self.selected.clone() else {
            return Action::None;
        };
        // Warm the more-info artwork only once the detail panel is open.
        if self.page == Page::Detail && self.artwork.can_prefetch() {
            let _ = self.image(&item, "Backdrop");
            let _ = self.image(&item, "Logo");
            if item.kind == "Series" {
                if let Some(episode) = self.current_episode() {
                    let kind = if episode.backdrop_image_tags.is_empty() {
                        "Preview"
                    } else {
                        "Backdrop"
                    };
                    let _ = self.image(&episode, kind);
                }
            }
        }
        let t = self.detail.value.clamp(0., 1.);
        if let Some(tex) = self.player.as_ref().and_then(|p| p.texture.clone()) {
            if self.page == Page::Detail && self.trailer.value > 0.015 {
                tex_cover(p, r, &tex, self.trailer.value);
                p.rect_filled(r, 0., black(self.trailer.value * 0.25));
            }
        }
        let z = self.rendered_grid_zoom();
        let tile = vec2(135., 203.) * s * z;
        let dx = self.x.value.round() - self.x.value;
        let dy = self.y.value.round() - self.y.value;
        let lift = (-(dx * dx + dy * dy) * 2.7).exp() * ((z - 0.32) / 0.68).clamp(0., 1.);
        let origin = r.center() + vec2(dx * 142., dy * 210.) * s * z;
        let (final_size, width, font, labels) = self.detail_layout(p, r, s, &item);
        let destination = r.center() - vec2((width + 24. * s) * 0.5, 0.);
        let size = tile * (1. + lift * 0.48);
        let card = Rect::from_center_size(
            origin + (destination - origin) * t,
            size + (final_size - size) * t,
        );
        let panel = Rect::from_min_size(
            card.right_top() + vec2(24. * s, 0.),
            vec2(width, card.height()),
        );
        let backdrop = Rect::from_min_max(
            card.left_top(),
            pos2(panel.right() + 24. * s, card.bottom()),
        );
        gradient(p, backdrop, black(0.92 * t), black(0.), true);
        self.poster(p, card, &item, 1.);
        let clip = p.with_clip_rect(panel.intersect(r));
        let poster_painter = p;
        let p = &clip;
        // Keep glyph metrics fixed while the poster and panel animate.
        let s = font;
        let galley = clip.layout_no_wrap(
            item.name.replace(['\n', '\r'], " "),
            FontId::proportional(44. * s),
            Color32::WHITE,
        );
        let title_height = galley.size().y;
        let padding = 12. * s;
        let title_rect = Rect::from_min_size(
            panel.min + vec2(0., padding),
            vec2(panel.width(), title_height),
        );
        let overflow = (galley.size().x - title_rect.width()).max(0.);
        let offset = marquee_offset(p.ctx(), self.clock, self.title_marquee_started, overflow, s);
        let title_painter = clip.with_clip_rect(title_rect.intersect(clip.clip_rect()));
        let fade = (28. * s).min(title_rect.width() * 0.25).max(1.);
        let left_strength = (offset / fade).clamp(0., 1.);
        let right_strength = ((overflow - offset) / fade).clamp(0., 1.);
        // Use the text renderer: galley row meshes contain font-atlas texel UVs,
        // not the normalized UVs expected by ordinary Shape::mesh rendering.
        let title_pos = title_rect.min - vec2(offset, 0.);
        let left_edge = title_rect.left() + if left_strength > 0. { fade } else { 0. };
        let right_edge = title_rect.right() - if right_strength > 0. { fade } else { 0. };
        let draw_strip = |x0: f32, x1: f32, alpha: f32| {
            if x1 <= x0 {
                return;
            }
            let strip =
                Rect::from_min_max(pos2(x0, title_rect.top()), pos2(x1, title_rect.bottom()));
            let clipped = title_painter.with_clip_rect(strip.intersect(title_painter.clip_rect()));
            clipped.galley_with_override_text_color(title_pos, galley.clone(), white(t * alpha));
        };
        draw_strip(left_edge, right_edge, 1.);
        // Only the narrow overflowing edges need additional clipped text draws.
        const FADE_STEPS: usize = 12;
        for (start, end, strength, reverse) in [
            (title_rect.left(), left_edge, left_strength, false),
            (right_edge, title_rect.right(), right_strength, true),
        ] {
            if strength <= 0. {
                continue;
            }
            for i in 0..FADE_STEPS {
                let a = i as f32 / FADE_STEPS as f32;
                let b = (i + 1) as f32 / FADE_STEPS as f32;
                let mid = (a + b) * 0.5;
                let ramp = if reverse { 1. - mid } else { mid };
                draw_strip(
                    start + (end - start) * a,
                    start + (end - start) * b,
                    1. - strength * (1. - ramp),
                );
            }
        }
        label(
            p,
            panel.min + vec2(0., padding + title_height + 13. * s),
            &item.metadata(),
            20. * s,
            t * 0.75,
            false,
        );
        // The text panel starts exactly at the label origin. Give the action
        // halos room outside that edge without relaxing the title marquee clip.
        let action_clip = poster_painter.with_clip_rect(panel.expand(12.).intersect(r));
        let menu_top = padding + title_height + 40. * s;
        let step = ((card.height() - menu_top - padding) / labels.len() as f32)
            .min(32. * s)
            .max(1.);
        let mut a = Action::None;
        for (i, label_text) in labels.iter().enumerate() {
            let rr = Rect::from_min_size(
                panel.min + vec2(0., menu_top + i as f32 * step),
                vec2(panel.width(), step),
            );
            let reserve = if i == 0 { 32. * s } else { 0. };
            let measured = p
                .layout_no_wrap(
                    label_text.clone(),
                    FontId::proportional(23. * s),
                    Color32::WHITE,
                )
                .size()
                .x;
            let label_size = 23. * s * ((rr.width() - reserve).max(1.) / measured.max(1.)).min(1.);
            if row(
                ui,
                &action_clip,
                rr,
                label_text,
                label_size,
                self.detail_index == i,
                ("detail", i),
                t,
            ) {
                a = Action::Detail(i);
            }
            if i == 0 && (!item.container() || item.kind == "Series") {
                let resume = if item.kind == "Series" {
                    self.current_episode()
                } else {
                    Some(item.clone())
                };
                if let Some(resume) = resume {
                    let x = (rr.left()
                        + p.layout_no_wrap(
                            label_text.clone(),
                            FontId::proportional(label_size),
                            Color32::WHITE,
                        )
                        .size()
                        .x
                        + 17. * s)
                        .min(rr.right() - 10. * s);
                    resume_ring(p, pos2(x, rr.center().y), 9. * s, &resume, t);
                }
            }
        }
        if item.user_data.playback_position_ticks > 0 {
            let fraction = item.user_data.playback_position_ticks as f32
                / item.run_time_ticks.unwrap_or(1).max(1) as f32;
            let rr = Rect::from_min_size(
                card.left_bottom() + vec2(0., -5. * s),
                vec2(card.width() * fraction.clamp(0., 1.), 5. * s),
            );
            poster_painter.rect_filled(rr, 0., Color32::from_rgb(214, 74, 63));
        }
        a
    }
}

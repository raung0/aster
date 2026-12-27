use super::{
    paint::{label_with_glow_mode, menu_list_window},
    playback::lucide_player_icon,
    *,
};

fn watched_check(p: &Painter, center: Pos2, size: f32, alpha: f32) {
    lucide_player_icon(p, center, size, "check", white(alpha));
}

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

fn list_fade(
    p: &Painter,
    top: f32,
    bottom: f32,
    fade: f32,
    upper: bool,
    lower: bool,
    mut draw: impl FnMut(&Painter, f32),
) {
    let fade = fade.min((bottom - top).max(0.) * 0.5);
    let clip = p.clip_rect();
    let center_top = top + if upper { fade } else { 0. };
    let center_bottom = bottom - if lower { fade } else { 0. };
    let strip = |y0: f32, y1: f32| {
        p.with_clip_rect(clip.intersect(Rect::from_min_max(
            pos2(clip.left(), y0),
            pos2(clip.right(), y1),
        )))
    };
    draw(&strip(center_top, center_bottom), 1.);
    for i in 0..12 {
        let a = i as f32 / 12.;
        let b = (i + 1) as f32 / 12.;
        if upper {
            draw(&strip(top + fade * a, top + fade * b), (a + b) * 0.5);
        }
        if lower {
            draw(&strip(bottom - fade * b, bottom - fade * a), (a + b) * 0.5);
        }
    }
}

fn marquee_offset(ctx: &Context, clock: f32, started: f32, overflow: f32, s: f32) -> f32 {
    let travel = overflow / (65. * s).max(1.);
    let pause = 1.4;
    let elapsed = (clock - started - 0.35).max(0.);
    let phase = elapsed % (2. * (pause + travel));
    if overflow > 0. {
        let delay = if phase < pause {
            pause - phase + (started + 0.35 - clock).max(0.)
        } else if phase >= pause + travel && phase < 2. * pause + travel {
            2. * pause + travel - phase
        } else {
            0.016
        };
        ctx.request_repaint_after_secs(delay);
    }
    if phase < pause {
        0.
    } else if phase < pause + travel {
        (phase - pause) / travel.max(0.001) * overflow
    } else if phase < 2. * pause + travel {
        overflow
    } else {
        (1. - (phase - 2. * pause - travel) / travel.max(0.001)) * overflow
    }
    .clamp(0., overflow)
}

impl App {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn menu_column_label(
        &self,
        p: &Painter,
        pos: Pos2,
        text: &str,
        s: f32,
        alpha: f32,
        focused: bool,
        id: Id,
    ) {
        let size = MENU_FONT_SIZE * s;
        if !focused {
            label(p, pos, text, size, alpha, false);
            return;
        }

        let started = p.ctx().data_mut(|data| {
            let key = Id::new("menu-marquee");
            if let Some((previous, started)) = data.get_temp::<(Id, f32)>(key) {
                if previous == id {
                    return started;
                }
            }
            data.insert_temp(key, (id, self.clock));
            self.clock
        });
        let width = p
            .layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::WHITE)
            .size()
            .x;
        let overflow = (pos.x + width - p.clip_rect().right()).max(0.);
        if overflow <= 0. {
            label(p, pos, text, size, alpha, true);
            return;
        }

        let mut clip = p.clip_rect();
        clip.min.x = clip.min.x.max(pos.x);
        let offset = marquee_offset(p.ctx(), self.clock, started, overflow, s);
        label(
            &p.with_clip_rect(clip),
            pos - vec2(offset, 0.),
            text,
            size,
            alpha,
            true,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn menu_column(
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
            let text = text.as_ref();
            self.menu_column_label(
                &painter,
                pos2(r.left(), y + i as f32 * MENU_ROW_HEIGHT * s),
                text,
                s,
                dim * if focused { 1. } else { 0.65 },
                focused && active,
                Id::new((self.page as u8, i, text)),
            );
        }
    }

    fn constellation(&self, p: &Painter, r: Rect, scale: f32, page: Page) {
        p.rect_filled(r, 0., Color32::BLACK);
        let menu = page == Page::Menu || page.is_menu_submenu();
        let limit = r.height() * 0.22;
        let mut points = Vec::with_capacity(if menu { 160 } else { 76 });
        let offset = if menu {
            self.menu_parallax()
        } else {
            Vec2::ZERO
        };
        for n in 0..76 {
            let n = n as f32;
            let x = (n * 0.6180339).fract() + 0.017 * (self.clock * 0.21 + n).sin();
            let y = (n * 0.41421356).fract() + 0.022 * (self.clock * 0.14 + n * 1.7).cos();
            if menu {
                let x = (x + offset.x).rem_euclid(1.);
                let y = (y + offset.y).rem_euclid(1.);
                // Continue the field just past the edges so links scroll out with their stars.
                for dy in [-1., 0., 1.] {
                    for dx in [-1., 0., 1.] {
                        let point = r.min + vec2((x + dx) * r.width(), (y + dy) * r.height());
                        if r.expand(limit).contains(point) {
                            points.push(point);
                        }
                    }
                }
            } else {
                points.push(r.min + vec2(x * r.width(), y * r.height()));
            }
        }
        let limit_sq = limit * limit;
        for i in 0..points.len() {
            for j in i + 1..points.len() {
                let distance_sq = points[i].distance_sq(points[j]);
                if distance_sq < limit_sq {
                    p.line_segment(
                        [points[i], points[j]],
                        Stroke::new(scale, white(0.10 * (1. - distance_sq.sqrt() / limit))),
                    );
                }
            }
            p.circle_filled(points[i], 1.7 * scale, white(0.21));
        }
        gradient(p, r, black(0.30), black(0.), true);
    }

    fn menu_parallax(&self) -> Vec2 {
        let settings = self.menu_submenu_slide.value.clamp(0., 1.);
        let submenu = self.language_slide.value.clamp(0., 1.);
        let child = self.language_child_slide.value.clamp(0., 1.);
        let quit = self.quit_slide.value.clamp(0., 1.);
        vec2(
            0.03 * quit - 0.009 * settings - 0.035 * submenu - 0.05 * child,
            0.,
        )
    }
    pub(super) fn update_resume_art(&mut self) {
        if self.menu_submenu_page != Page::ContinueWatching {
            self.resume_art = None;
            self.resume_art_previous = None;
            return;
        }
        // Keep the artwork available for the closing and playback transitions.
        if self.page != Page::ContinueWatching {
            return;
        }
        let (desired, loading) =
            self.resume_items
                .get(self.resume_index)
                .cloned()
                .map_or((None, false), |item| {
                    let (backdrop, loading) = if item.backdrop_image_tags.is_empty() {
                        (None, false)
                    } else {
                        self.image_with_loading(&item, "ResumeBackdrop")
                    };
                    if backdrop.is_some() || loading {
                        (backdrop, loading)
                    } else {
                        let (parent, loading) =
                            self.image_with_loading(&item, "ResumeParentBackdrop");
                        if parent.is_some() || loading {
                            (parent, loading)
                        } else if item.has_primary() || item.kind == "Episode" {
                            self.image_with_loading(&item, "ResumePrimary")
                        } else {
                            (None, false)
                        }
                    }
                });
        if !loading
            && self.resume_art.as_ref().map(|art| art.texture.id())
                != desired.as_ref().map(TextureHandle::id)
        {
            let artwork = desired.map(|texture| ResumeArtwork {
                texture,
                row: self.resume_index as f32,
            });
            self.resume_art_previous = std::mem::replace(&mut self.resume_art, artwork);
            self.resume_art_since = self.clock;
        }
        if self.clock - self.resume_art_since >= 0.25 {
            self.resume_art_previous = None;
        }
    }

    fn paint_resume_background(&self, p: &Painter, r: Rect, opacity: f32) {
        let slide = if self.page == Page::Playing {
            1.
        } else {
            self.menu_submenu_slide.value.clamp(0., 1.)
        };
        // Each layer keeps its own anchor when focus moves to another row.
        let cover = |art: &ResumeArtwork| {
            let row_offset = (self.resume_scroll.value - art.row).clamp(-1., 1.);
            r.expand2(r.size() * 0.05).translate(vec2(
                (-0.009 * slide + 0.025 * (1. - slide)) * r.width(),
                -0.02 * row_offset * r.height(),
            ))
        };
        let blend = ((self.clock - self.resume_art_since) / 0.25).clamp(0., 1.);
        let alpha = slide * opacity;
        let incoming = if self.resume_art.is_some() {
            alpha * blend
        } else {
            0.
        };
        let outgoing = alpha * (1. - blend);
        if let Some(old) = &self.resume_art_previous {
            // The incoming layer also attenuates the layer underneath it.
            tex_cover(
                p,
                cover(old),
                &old.texture,
                (outgoing / (1. - incoming).max(f32::EPSILON)).clamp(0., 1.),
            );
        }
        if let Some(art) = &self.resume_art {
            tex_cover(p, cover(art), &art.texture, incoming);
        }
        let shade = incoming
            + if self.resume_art_previous.is_some() {
                outgoing
            } else {
                0.
            };
        gradient(p, r, black(0.9 * shade), black(0.32 * shade), true);
    }

    pub(super) fn continue_watching(&self, p: &Painter, r: Rect, s: f32) {
        let active = self.page == Page::ContinueWatching;
        if self.resume_items.is_empty() {
            let text = if self.resume_loading {
                "loading…"
            } else if self.resume_failed {
                "could not load · select to retry"
            } else {
                "nothing to resume"
            };
            self.menu_column(
                p,
                r,
                s,
                std::iter::once(text),
                0.,
                0,
                active && self.resume_failed,
                1.,
            );
        } else {
            let rows = self.resume_items.iter().map(|item| {
                if let Some(series) = &item.series_name {
                    format!("{series} · {}", item.name)
                } else {
                    item.name.clone()
                }
            });
            self.menu_column(
                p,
                r,
                s,
                rows,
                self.resume_scroll.value,
                self.resume_index,
                active,
                1.,
            );
        }
    }

    pub(super) fn paint_live_background(
        &self,
        p: &Painter,
        viewport: Rect,
        page: Page,
        scale: f32,
        opacity: f32,
    ) {
        if has_constellation(page) {
            let rect = scene_scale(viewport, scale) * viewport;
            let mut background = p.clone();
            background.set_opacity(opacity);
            self.constellation(
                &background.with_clip_rect(rect.intersect(viewport)),
                rect,
                scale,
                page,
            );
            if matches!(page, Page::ContinueWatching | Page::Menu)
                && self.menu_submenu_page == Page::ContinueWatching
            {
                self.paint_resume_background(
                    &p.with_clip_rect(rect.intersect(viewport)),
                    rect,
                    opacity,
                );
            }
        }
    }
    pub(super) fn menu_with_slide(
        &mut self,
        _ui: &mut Ui,
        p: &Painter,
        r: Rect,
        s: f32,
        t: f32,
    ) -> Action {
        let a = Action::None;
        let mut labels: Vec<String> = self
            .libraries
            .iter()
            .map(|x| x.name.to_lowercase())
            .collect();
        labels.extend(MENU_SUBMENUS.map(|(_, label)| label.into()));
        let step = MENU_ROW_HEIGHT * s;
        for (i, text) in labels.iter().enumerate() {
            let y = r.center().y + (i as f32 - self.menu_scroll.value) * step;
            let rr = Rect::from_min_size(
                pos2(r.left() + (65. - 38. * t) * s, y - step * 0.5),
                vec2(r.width() * 0.55, step),
            );
            if !rr.intersects(r) {
                continue;
            }
            let slide = t;
            let clip = r;
            label(
                &p.with_clip_rect(clip),
                rr.left_center(),
                text,
                MENU_FONT_SIZE * s,
                (1. - 0.65 * slide) * if self.menu_index == i { 1. } else { 0.78 },
                self.menu_index == i
                    && self.page == Page::Menu
                    && !self.quit_open
                    && self.quit_slide.value < 0.001,
            );
        }
        a
    }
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
            .and_then(|(id, x, y)| {
                let i = items.iter().position(|item| item.id == *id)?;
                let (x, y) = motion::nearest(i, items.len(), *x, *y);
                Some(vec2(x, y))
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
        if self.page == Page::Detail && self.pending.len() < 12 {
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
            let editing = self.keyboard && self.field == field;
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
                editing.then_some(self.caret),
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
            let focused = response.hovered() || (self.keyboard && self.field == Field::Search);
            search_field_outline(p, rr, s, t, focused);
            let clip = p.with_clip_rect(rr.shrink(8.));
            input_text(
                &clip,
                rr.left_center() + vec2(18. * s, 0.),
                if self.query.is_empty() && !self.keyboard {
                    "what do you want to watch?"
                } else {
                    &self.query
                },
                22. * s,
                t,
                (self.keyboard && self.field == Field::Search).then_some(self.caret),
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
    pub(super) fn overview_ui(&mut self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        self.overview_forward_targets.clear();
        let Some(item) = self.selected.clone() else {
            return Action::Back;
        };
        let t = self.overview.value.clamp(0., 1.);
        let shifted = r.translate(vec2(r.width() * (1. - t), 0.));
        let painter = p.with_clip_rect(p.clip_rect().intersect(r));
        let p = &painter;
        p.rect_filled(r, 0., black(t));
        let focus = ui
            .ctx()
            .data(|d| d.get_temp::<GestureFocus>(GestureFocus::id()))
            .and_then(|f| f.selected);
        let mut candidate = None;
        if self.browsing {
            if let Some(season) = self.season {
                candidate = self
                    .episodes
                    .iter()
                    .filter(|e| e.parent_index_number == Some(season))
                    .enumerate()
                    .find(|(i, _)| focus == Some(ui.id().with(("episode", *i))))
                    .map(|(_, e)| e.clone());
            } else {
                let mut numbers: Vec<_> = self
                    .episodes
                    .iter()
                    .filter_map(|e| e.parent_index_number)
                    .collect();
                numbers.sort();
                numbers.dedup();
                if let Some(n) = numbers
                    .iter()
                    .enumerate()
                    .find(|(i, _)| focus == Some(ui.id().with(("episode", *i))))
                    .map(|(_, n)| *n)
                {
                    candidate = self
                        .seasons
                        .iter()
                        .find(|e| e.index_number == Some(n) && !e.backdrop_image_tags.is_empty())
                        .cloned()
                        .or_else(|| {
                            self.episodes
                                .iter()
                                .find(|e| e.parent_index_number == Some(n))
                                .cloned()
                        });
                }
            }
        } else if item.kind == "Series"
            && (0..2).any(|i| focus == Some(ui.id().with(("overview", i))))
        {
            candidate = self.current_episode();
        }
        let desired = if let Some(ref target) = candidate {
            if !target.backdrop_image_tags.is_empty() {
                self.image(target, "Backdrop")
            } else {
                self.image(target, "Preview")
            }
        } else {
            None
        };
        let desired = desired
            .filter(|tex| {
                let size = tex.size_vec2();
                size.x >= 960. && size.y >= 540. && size.x / size.y >= 1.3
            })
            .or_else(|| self.image(&item, "Backdrop"));
        if let Some(tex) = desired {
            if self.preview.as_ref().map(|old| old.id()) != Some(tex.id()) {
                self.preview_previous = self.preview.replace(tex);
                self.preview_since = self.clock;
            }
        } else if self.preview.is_none() {
            self.preview = self.image(&item, "Backdrop");
        }
        let blend = ((self.clock - self.preview_since) / 0.25).clamp(0., 1.);
        if blend < 1. {
            p.ctx().request_repaint_after_secs(0.016);
        }
        if let Some(old) = &self.preview_previous {
            tex_fit(p, shifted, old, 1.);
        }
        if let Some(tex) = &self.preview {
            tex_fit(
                p,
                shifted,
                tex,
                if self.preview_previous.is_some() {
                    blend
                } else {
                    1.
                },
            );
        }
        if blend >= 1. {
            self.preview_previous = None;
        }
        gradient(
            p,
            Rect::from_min_max(
                shifted.min,
                shifted.min + vec2(r.width() * 0.85, r.height()),
            ),
            black(0.96),
            black(0.),
            true,
        );
        let mut menu = self.overview_menu(ui.ctx());
        let controls = r.translate(vec2(-r.width() * (1. - t), 0.));
        let (start, header_action) = self.overview_header(ui, p, controls, s, t, &item);
        let actions_clip = p.clip_rect().intersect(Rect::from_min_max(
            pos2(p.clip_rect().left(), start),
            p.clip_rect().right_bottom(),
        ));
        if !actions_clip.is_positive() {
            return header_action;
        }
        let actions_painter = p.with_clip_rect(actions_clip);
        let p = &actions_painter;
        let progress = self.overview_menu_slide.value.clamp(0., 1.);
        let key = GestureFocus::id();
        let action = if let Some((mut outgoing, forward)) = self.overview_menu_outgoing {
            let enabled = ui.ctx().data_mut(|d| {
                let focus = d.get_temp_mut_or_default::<GestureFocus>(key);
                std::mem::replace(&mut focus.enabled, false)
            });
            let distance = if forward { r.width() } else { -r.width() };
            for (panel, offset) in [
                (&mut outgoing, -progress * distance),
                (&mut menu, (1. - progress) * distance),
            ] {
                let rect = controls.translate(vec2(offset, 0.));
                let clip = p.clip_rect().intersect(rect);
                if clip.is_positive() {
                    self.overview_content(
                        ui,
                        &p.with_clip_rect(clip),
                        rect,
                        s,
                        t,
                        &item,
                        start,
                        panel,
                    );
                }
            }
            ui.ctx()
                .data_mut(|d| d.get_temp_mut_or_default::<GestureFocus>(key).enabled = enabled);
            Action::None
        } else {
            if let Some(selected) = self.overview_menu_focus.take() {
                ui.ctx().data_mut(|d| {
                    d.get_temp_mut_or_default::<GestureFocus>(key).selected = Some(selected)
                });
            }
            self.overview_content(ui, p, controls, s, t, &item, start, &mut menu)
        };
        self.list_offset = menu.offset;
        if matches!(action, Action::None) {
            header_action
        } else {
            action
        }
    }

    fn overview_header(
        &mut self,
        ui: &mut Ui,
        p: &Painter,
        r: Rect,
        s: f32,
        t: f32,
        item: &Item,
    ) -> (f32, Action) {
        let x = r.left() + 62. * s;
        let w = r.width() * 0.57;
        let mut a = Action::None;
        let start = if let Some(logo) = self.image(item, "Logo") {
            let aspect = logo.size_vec2().x / logo.size_vec2().y.max(1.);
            let size = vec2((175. * s * aspect).min(w), 175. * s);
            let actual = vec2(size.x, size.x / aspect);
            let rr = Rect::from_min_size(pos2(x, r.top() + 85. * s), actual);
            p.image(
                logo.id(),
                rr,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                white(t),
            );
            rr.bottom() + 25. * s
        } else {
            let g = p.layout(
                item.name.clone(),
                FontId::proportional(46. * s),
                white(t),
                w,
            );
            let y = r.top() + 88. * s;
            p.galley(pos2(x, y), g.clone(), white(t));
            y + g.size().y + 28. * s
        };
        let desc = item
            .overview
            .as_deref()
            .unwrap_or("No description available.");
        let font = FontId::proportional(18. * s);
        let color = white(t * 0.68);
        let full = p.layout(desc.to_owned(), font.clone(), color, w);
        let limit = if self.expanded {
            (r.height() * 0.38).max(23. * s)
        } else {
            69. * s
        };
        let needs_toggle = full.size().y > 69. * s;
        let mut height = full.size().y;
        if needs_toggle {
            let toggle = if self.expanded {
                "read less"
            } else {
                "read more…"
            };
            let suffix = p.layout_no_wrap(toggle.to_owned(), font.clone(), color);
            let gap = 12. * s;
            // Find the longest word-boundary prefix with room for the inline action.
            let mut ends: Vec<usize> = desc
                .char_indices()
                .filter_map(|(i, c)| c.is_whitespace().then_some(i))
                .collect();
            ends.push(desc.len());
            let mut lo = 0;
            let mut hi = ends.len();
            let mut best = p.layout(String::new(), font.clone(), color, w);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let prefix = desc[..ends[mid]].trim_end();
                let candidate = p.layout(prefix.to_owned(), font.clone(), color, w);
                if candidate.size().y <= limit {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            for &end in ends[..lo].iter().rev() {
                let candidate = p.layout(desc[..end].trim_end().to_owned(), font.clone(), color, w);
                let right = candidate.rows.last().map_or(0., |row| row.rect.right());
                if right + gap + suffix.size().x <= w {
                    best = candidate;
                    break;
                }
            }
            let last = best.rows.last().map(|row| row.rect);
            let anchor = pos2(
                x + last.map_or(0., |rr| rr.right() + gap),
                start + last.map_or(suffix.size().y * 0.5, |rr| rr.center().y),
            );
            height = best.size().y.max(anchor.y - start + suffix.size().y * 0.5);
            p.galley(pos2(x, start), best, color);
            let rr = Rect::from_min_size(anchor - vec2(0., suffix.size().y * 0.5), suffix.size());
            // Do not register an invisible or clipped action in the focus graph.
            if t > 0.01 && (t < 0.999 || r.contains_rect(rr)) {
                let response = self
                    .overview_menu_outgoing
                    .is_none()
                    .then(|| hit(ui, rr, "read-more"));
                let hovered = response.as_ref().is_some_and(|response| response.hovered());
                label(p, rr.left_center(), toggle, 18. * s, t, hovered);
                p.line_segment(
                    [
                        pos2(rr.left(), rr.bottom() - 1. * s),
                        pos2(rr.right(), rr.bottom() - 1. * s),
                    ],
                    Stroke::new(1.0_f32, white(t * if hovered { 1. } else { 0.65 })),
                );
                if response.is_some_and(|response| response.clicked()) {
                    a = Action::ReadMore;
                }
            }
        } else {
            p.galley(pos2(x, start), full, color);
        }
        let mut y = start + height + 15. * s;
        let mut gx = x;
        for genre in item.genres.iter().take(7) {
            let g = p.layout_no_wrap(genre.clone(), FontId::proportional(15. * s), white(t));
            let width = g.size().x + 23. * s;
            if gx + width > x + w {
                gx = x;
                y += 32. * s;
            }
            let rr = Rect::from_min_size(pos2(gx, y), vec2(width, 26. * s));
            p.rect_stroke(
                rr,
                13.,
                Stroke::new(1.0_f32, white(0.6 * t)),
                StrokeKind::Inside,
            );
            centered(p, rr, genre, 15. * s, white(t));
            gx += width + 8. * s;
        }
        y += 47. * s;
        (y, a)
    }

    #[allow(clippy::too_many_arguments)]
    fn overview_content(
        &mut self,
        ui: &mut Ui,
        p: &Painter,
        r: Rect,
        s: f32,
        t: f32,
        item: &Item,
        start: f32,
        menu: &mut OverviewMenu,
    ) -> Action {
        let x = r.left() + 62. * s;
        let w = r.width() * 0.57;
        let mut a = Action::None;
        if menu.browsing {
            let mut entries: Vec<(String, Action)> = vec![];
            if menu.season.is_none() {
                let mut seasons = self
                    .episodes
                    .iter()
                    .filter_map(|e| e.parent_index_number)
                    .chain(self.seasons.iter().filter_map(|season| season.index_number))
                    .collect::<Vec<_>>();
                seasons.sort();
                seasons.dedup();
                for n in seasons {
                    let name = self
                        .seasons
                        .iter()
                        .find(|e| e.index_number == Some(n))
                        .map(|e| e.name.clone())
                        .unwrap_or_else(|| format!("season {n}"));
                    entries.push((name, Action::Season(Some(n))));
                }
            }
            // Keep the existing vertical focus order, but show season artwork beside
            // each season name. Episode rows retain their compact layout.
            if menu.season.is_none() && !entries.is_empty() {
                let available = (r.bottom() - start - 22. * s).max(0.);
                let step = (126. * s).min(available);
                if step < 32. * s {
                    return a;
                }
                let count = (available / step).floor().max(1.) as usize;
                menu.offset = menu_list_window(ui, "episode", entries.len(), count, menu.offset);
                let len = entries.len();
                let visual_offset = ui.ctx().animate_value_with_time(
                    ui.id().with("season-list-scroll"),
                    menu.offset as f32,
                    0.18,
                );
                for (i, (name, act)) in entries
                    .into_iter()
                    .enumerate()
                    .skip(menu.offset)
                    .take(count)
                {
                    let rr = Rect::from_min_size(
                        pos2(x, start + (i as f32 - visual_offset) * step),
                        vec2(w, step),
                    );
                    let response = hit(ui, rr, ("episode", i));
                    self.register_overview_submenu(ui, ("episode", i), &act, t);
                    let cover_h = step - 12. * s;
                    let cover = Rect::from_min_size(
                        rr.min + vec2(0., 6. * s),
                        vec2(cover_h * 2. / 3., cover_h),
                    );
                    let season_item = match &act {
                        Action::Season(Some(n)) => self
                            .seasons
                            .iter()
                            .find(|e| e.index_number == Some(*n))
                            .cloned(),
                        _ => None,
                    };
                    let watched = season_item.as_ref().map_or_else(
                        || {
                            if let Action::Season(Some(n)) = &act {
                                let mut episodes = self
                                    .episodes
                                    .iter()
                                    .filter(|e| e.parent_index_number == Some(*n))
                                    .peekable();
                                episodes.peek().is_some() && episodes.all(|e| e.user_data.played)
                            } else {
                                false
                            }
                        },
                        |season| season.user_data.played,
                    );
                    let art = season_item
                        .as_ref()
                        .and_then(|season| self.image(season, "Primary"));
                    let art = art.or_else(|| self.image(item, "Primary"));
                    let text_x = cover.right() + 16. * s;
                    list_fade(
                        p,
                        start,
                        start + count as f32 * step,
                        54. * s,
                        visual_offset > 0.001,
                        visual_offset < len.saturating_sub(count) as f32 - 0.001,
                        |p, opacity| {
                            if let Some(texture) = &art {
                                tex_fit(p, cover, texture, t * opacity);
                            } else {
                                p.rect_filled(cover, 0., white(t * opacity * 0.06));
                            }
                            let clipped = p.with_clip_rect(
                                Rect::from_min_max(
                                    pos2(text_x - 8. * s, rr.top()),
                                    rr.right_bottom(),
                                )
                                .intersect(p.clip_rect()),
                            );
                            label(
                                &clipped,
                                pos2(text_x, rr.center().y),
                                &name,
                                23. * s,
                                t * opacity * if response.hovered() { 1. } else { 0.78 },
                                response.hovered(),
                            );
                            if watched {
                                let width = p
                                    .layout_no_wrap(
                                        name.clone(),
                                        FontId::proportional(23. * s),
                                        Color32::WHITE,
                                    )
                                    .size()
                                    .x;
                                watched_check(
                                    &clipped,
                                    pos2(text_x + width + 15. * s, rr.center().y),
                                    22. * s,
                                    t * opacity,
                                );
                            }
                        },
                    );
                    if response.clicked() {
                        a = act;
                    }
                }
                return a;
            }
            if menu.season.is_some() || entries.is_empty() {
                for e in self
                    .episodes
                    .iter()
                    .filter(|e| menu.season.is_none_or(|s| e.parent_index_number == Some(s)))
                {
                    entries.push((
                        format!("{:02}  {}", e.index_number.unwrap_or(0), e.name),
                        Action::Play(e.clone(), true),
                    ));
                }
            }
            let step = 37. * s;
            let count = ((r.bottom() - start - 22. * s) / step).floor().max(1.) as usize;
            menu.offset = menu_list_window(ui, "episode", entries.len(), count, menu.offset);
            let len = entries.len();
            let visual_offset = ui.ctx().animate_value_with_time(
                ui.id().with(("episode-list-scroll", menu.season)),
                menu.offset as f32,
                0.18,
            );
            for (i, (name, act)) in entries
                .into_iter()
                .enumerate()
                .skip(menu.offset)
                .take(count)
            {
                let rr = Rect::from_min_size(
                    pos2(x, start + (i as f32 - visual_offset) * step),
                    vec2(w, step),
                );
                let response = hit(ui, rr, ("episode", i));
                let watched = matches!(&act, Action::Play(episode, _) if episode.user_data.played);
                list_fade(
                    p,
                    start,
                    start + count as f32 * step,
                    37. * s,
                    visual_offset > 0.001,
                    visual_offset < len.saturating_sub(count) as f32 - 0.001,
                    |p, opacity| {
                        let text_painter = p.with_clip_rect(
                            p.clip_rect()
                                .intersect(Rect::from_min_max(rr.min, rr.right_bottom())),
                        );
                        label(
                            &text_painter,
                            rr.left_center(),
                            &name,
                            23. * s,
                            t * opacity * if response.hovered() { 1. } else { 0.78 },
                            response.hovered(),
                        );
                        if watched {
                            let width = p
                                .layout_no_wrap(
                                    name.clone(),
                                    FontId::proportional(23. * s),
                                    Color32::WHITE,
                                )
                                .size()
                                .x;
                            watched_check(
                                &text_painter,
                                pos2(rr.left() + width + 15. * s, rr.center().y),
                                22. * s,
                                t * opacity,
                            );
                        }
                    },
                );
                if response.clicked() {
                    a = act;
                }
            }
            return a;
        }
        let y = start;
        let actions = if item.kind == "Series" {
            let e = self.current_episode();
            let suffix = e
                .as_ref()
                .map(|e| {
                    format!(
                        " (s{}e{} · {})",
                        e.parent_index_number.unwrap_or(0),
                        e.index_number.unwrap_or(0),
                        e.name
                    )
                })
                .unwrap_or_default();
            vec![
                (
                    format!(
                        "{}{suffix}",
                        if e.as_ref()
                            .is_some_and(|ep| ep.user_data.playback_position_ticks > 0)
                        {
                            "continue watching"
                        } else {
                            "start watching"
                        }
                    ),
                    Action::Detail(0),
                ),
                (
                    format!("play episode from beginning{suffix}"),
                    Action::Detail(1),
                ),
                (
                    format!(
                        "browse {}",
                        e.as_ref()
                            .and_then(|ep| self
                                .seasons
                                .iter()
                                .find(|season| season.index_number == ep.parent_index_number))
                            .map(|season| season.name.clone())
                            .unwrap_or_else(|| "current season".into())
                    ),
                    Action::Season(e.and_then(|e| e.parent_index_number)),
                ),
                ("browse all seasons".into(), Action::Season(None)),
                (
                    (if item.user_data.is_favorite {
                        "remove from favorites"
                    } else {
                        "add to favorites"
                    })
                    .into(),
                    Action::Detail(2),
                ),
            ]
        } else {
            vec![
                (
                    (if item.container() {
                        "browse items"
                    } else if item.user_data.playback_position_ticks > 0 {
                        "continue watching"
                    } else {
                        "play"
                    })
                    .into(),
                    Action::Detail(0),
                ),
                (
                    (if item.container() {
                        "browse collection"
                    } else {
                        "play from beginning"
                    })
                    .into(),
                    Action::Detail(1),
                ),
                (
                    (if item.user_data.is_favorite {
                        "remove from favorites"
                    } else {
                        "add to favorites"
                    })
                    .into(),
                    Action::Detail(2),
                ),
                (
                    (if item.user_data.played {
                        "mark unwatched"
                    } else {
                        "mark watched"
                    })
                    .into(),
                    Action::Detail(4),
                ),
            ]
        };
        for (i, (name, act)) in actions.into_iter().enumerate() {
            let rr = Rect::from_min_size(pos2(x, y + i as f32 * 34. * s), vec2(w, 34. * s));
            let reserve = if i == 0 { 32. * s } else { 0. };
            let measured = p
                .layout_no_wrap(name.clone(), FontId::proportional(23. * s), Color32::WHITE)
                .size()
                .x;
            let label_size = 23. * s * ((rr.width() - reserve).max(1.) / measured.max(1.)).min(1.);
            if t >= 0.999 && !r.contains_rect(rr) {
                continue;
            }
            self.register_overview_submenu(ui, ("overview", i), &act, t);
            if row(ui, p, rr, &name, label_size, false, ("overview", i), t) {
                a = act;
            }
            if i == 0 && (!item.container() || item.kind == "Series") {
                let resume = if item.kind == "Series" {
                    self.current_episode()
                } else {
                    Some(item.clone())
                };
                if let Some(resume) = resume {
                    let x = rr.left()
                        + p.layout_no_wrap(
                            name.clone(),
                            FontId::proportional(label_size),
                            Color32::WHITE,
                        )
                        .size()
                        .x
                        + 17. * s;
                    resume_ring(p, pos2(x, rr.center().y), 9. * s, &resume, t);
                }
            }
        }
        a
    }

    fn register_overview_submenu(&mut self, ui: &Ui, id: (&str, usize), action: &Action, t: f32) {
        if t >= 0.999 && self.overview_menu_outgoing.is_none() {
            if let Action::Season(season) = action {
                self.overview_forward_targets
                    .push((ui.id().with(id), *season));
            }
        }
    }
}

pub(super) fn has_constellation(page: Page) -> bool {
    matches!(page, Page::Login | Page::Menu) || page.is_menu_submenu()
}

fn resume_ring(p: &Painter, center: Pos2, radius: f32, item: &Item, alpha: f32) {
    let fraction = item
        .run_time_ticks
        .filter(|v| *v > 0 && item.user_data.playback_position_ticks > 0)
        .map(|duration| item.user_data.playback_position_ticks as f32 / duration as f32)
        .or_else(|| item.user_data.played_percentage.map(|v| v as f32 / 100.))
        .unwrap_or(0.)
        .clamp(0., 1.);
    if fraction <= 0. {
        return;
    }
    p.circle_stroke(center, radius, Stroke::new(1.5_f32, white(alpha * 0.35)));
    let points = (0..=48)
        .map(|i| {
            let angle =
                -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * fraction * i as f32 / 48.;
            center + vec2(angle.cos(), angle.sin()) * radius
        })
        .collect::<Vec<_>>();
    p.add(egui::Shape::line(
        points,
        Stroke::new(2.5_f32, white(alpha)),
    ));
}

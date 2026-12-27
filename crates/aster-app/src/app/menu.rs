//! Main menu shelves, scrolling, and title marquee behavior.

use super::*;

pub(super) struct ResumeShelf {
    pub(super) items: Vec<Item>,
    pub(super) index: usize,
    pub(super) scroll: Spring,
    pub(super) loading: bool,
    pub(super) failed: bool,
    pub(super) art: Option<ResumeArtwork>,
    pub(super) art_previous: Option<ResumeArtwork>,
    pub(super) art_since: f32,
}

impl Default for ResumeShelf {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            index: 0,
            scroll: Spring::new(0.),
            loading: false,
            failed: false,
            art: None,
            art_previous: None,
            art_since: 0.,
        }
    }
}

pub(super) fn marquee_offset(
    ctx: &Context,
    clock: f32,
    started: f32,
    overflow: f32,
    s: f32,
) -> f32 {
    let travel = overflow / (65. * s).max(1.);
    let pause = 1.4;
    let elapsed = (clock - started - 0.35).max(0.);
    // Pause at each end so the moving title remains readable before reversing.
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

        let offset = marquee_offset(p.ctx(), self.clock, started, overflow, s);
        let bounds = Rect::from_min_max(
            pos2(pos.x, p.clip_rect().top()),
            p.clip_rect().right_bottom(),
        );
        paint::marquee_fade(p, bounds, overflow, offset, 28. * s, |p, fade| {
            label(p, pos - vec2(offset, 0.), text, size, alpha * fade, true);
        });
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
            self.resume.art = None;
            self.resume.art_previous = None;
            return;
        }
        // Keep the artwork available for the closing and playback transitions.
        if self.page != Page::ContinueWatching {
            return;
        }
        let (desired, loading) =
            self.resume
                .items
                .get(self.resume.index)
                .cloned()
                .map_or((None, false), |item| {
                    // Prefer item artwork, then fall back to parent artwork for sparse libraries.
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
            && self.resume.art.as_ref().map(|art| art.texture.id())
                != desired.as_ref().map(TextureHandle::id)
        {
            let artwork = desired.map(|texture| ResumeArtwork {
                texture,
                row: self.resume.index as f32,
            });
            self.resume.art_previous = std::mem::replace(&mut self.resume.art, artwork);
            self.resume.art_since = self.clock;
        }
        if self.clock - self.resume.art_since >= 0.25 {
            self.resume.art_previous = None;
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
            let row_offset = (self.resume.scroll.value - art.row).clamp(-1., 1.);
            r.expand2(r.size() * 0.05).translate(vec2(
                (-0.009 * slide + 0.025 * (1. - slide)) * r.width(),
                -0.02 * row_offset * r.height(),
            ))
        };
        let blend = ((self.clock - self.resume.art_since) / 0.25).clamp(0., 1.);
        let alpha = slide * opacity;
        let incoming = if self.resume.art.is_some() {
            alpha * blend
        } else {
            0.
        };
        let outgoing = alpha * (1. - blend);
        if let Some(old) = &self.resume.art_previous {
            // The incoming layer also attenuates the layer underneath it.
            tex_cover(
                p,
                cover(old),
                &old.texture,
                (outgoing / (1. - incoming).max(f32::EPSILON)).clamp(0., 1.),
            );
        }
        if let Some(art) = &self.resume.art {
            tex_cover(p, cover(art), &art.texture, incoming);
        }
        let shade = incoming
            + if self.resume.art_previous.is_some() {
                outgoing
            } else {
                0.
            };
        gradient(p, r, black(0.9 * shade), black(0.32 * shade), true);
    }

    pub(super) fn continue_watching(&self, p: &Painter, r: Rect, s: f32) {
        let active = self.page == Page::ContinueWatching;
        if self.resume.items.is_empty() {
            let text = if self.resume.loading {
                "loading…"
            } else if self.resume.failed {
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
                active && self.resume.failed,
                1.,
            );
        } else {
            let rows = self.resume.items.iter().map(|item| {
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
                self.resume.scroll.value,
                self.resume.index,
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
}

pub(super) fn has_constellation(page: Page) -> bool {
    matches!(page, Page::Login | Page::Menu) || page.is_menu_submenu()
}

//! Overview screen layout and its scrolling, fading item lists.

use super::{
    paint::{menu_list_window, resume_ring, watched_check},
    *,
};

fn list_fade(
    p: &Painter,
    top: f32,
    bottom: f32,
    fade: f32,
    upper: bool,
    lower: bool,
    mut draw: impl FnMut(&Painter, f32),
) {
    // Clip successive horizontal strips with increasing opacity to fade only
    // the rows that cross the top or bottom edge of the scrolling viewport.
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

impl App {
    pub(super) fn overview_menu(&self, ctx: &Context) -> OverviewMenu {
        OverviewMenu {
            browsing: self.browsing,
            season: self.season,
            offset: self.list_offset,
            focus: ctx
                .data(|d| d.get_temp::<GestureFocus>(GestureFocus::id()))
                .and_then(|focus| focus.selected)
                .or(self.overview_menu_focus),
        }
    }

    pub(super) fn slide_overview_menu(&mut self, ctx: &Context, next: OverviewMenu, forward: bool) {
        self.overview_row_press = None;
        self.overview_row_menu = None;
        self.overview_row_menu_outgoing = None;
        self.overview_row_slide.set(0.);
        let current = self.overview_menu(ctx);
        let reversed = self
            .overview_menu_outgoing
            .is_some_and(|(previous, direction)| {
                direction != forward
                    && previous.browsing == next.browsing
                    && previous.season == next.season
            });
        let start = if reversed {
            1. - self.overview_menu_slide.value.clamp(0., 1.)
        } else {
            0.
        };
        self.back_commit = None;
        let velocity = if reversed {
            -self.overview_menu_slide.velocity
        } else {
            0.
        };
        self.overview_menu_outgoing = Some((current, forward));
        self.overview_menu_slide.set(start);
        self.overview_menu_slide.target = 1.;
        self.overview_menu_slide.velocity = velocity;
        self.browsing = next.browsing;
        self.season = next.season;
        self.list_offset = next.offset;
        self.overview_menu_focus = next.focus;
        self.focus_pan = Vec2::ZERO;
        ctx.data_mut(|d| d.remove::<GestureFocus>(GestureFocus::id()));
        ctx.request_repaint();
    }

    pub(super) fn overview_ui(&mut self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        self.overview_forward_targets.clear();
        self.overview_row_targets.clear();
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
        if !self.browsing && self.overview_menu_outgoing.is_none() {
            ui.ctx().data_mut(|d| {
                let focus = d.get_temp_mut_or_default::<GestureFocus>(GestureFocus::id());
                if focus.enabled && focus.selected.is_none() {
                    focus.selected = Some(ui.id().with(("overview", 0)));
                }
            });
        }
        let mut menu = self.overview_menu(ui.ctx());
        let scroll_id = ui.id().with("overview-description-scroll");
        let mut scroll = ui
            .ctx()
            .data(|d| d.get_temp::<f32>(scroll_id).unwrap_or(0.));
        if self.expanded {
            let description = item
                .overview
                .as_deref()
                .unwrap_or("No description available.");
            let description_height = p
                .layout(
                    description.to_owned(),
                    FontId::proportional(18. * s),
                    Color32::WHITE,
                    r.width() * 0.57,
                )
                .size()
                .y;
            let max_scroll = (description_height + 320. * s - r.height()).max(0.);
            scroll = (scroll - ui.input(|input| input.raw_scroll_delta.y)).clamp(0., max_scroll);
        } else {
            scroll = 0.;
        }
        ui.ctx().data_mut(|d| d.insert_temp(scroll_id, scroll));
        let controls = r.translate(vec2(-r.width() * (1. - t), -scroll));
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
        let limit = 69. * s;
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
            let mut best = if self.expanded {
                full.clone()
            } else {
                p.layout("…".to_owned(), font.clone(), color, w)
            };
            while !self.expanded && lo < hi {
                let mid = (lo + hi) / 2;
                let prefix = desc[..ends[mid]].trim_end();
                let candidate = p.layout(format!("{prefix}…"), font.clone(), color, w);
                if candidate.size().y <= limit {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            for &end in ends[..lo].iter().rev() {
                let candidate = p.layout(
                    format!("{}…", desc[..end].trim_end()),
                    font.clone(),
                    color,
                    w,
                );
                let right = candidate.rows.last().map_or(0., |row| row.rect.right());
                if right + gap + suffix.size().x <= w {
                    best = candidate;
                    break;
                }
            }
            let last = best.rows.last().map(|row| row.rect);
            let anchor = if last.is_none_or(|rr| rr.right() + gap + suffix.size().x <= w) {
                pos2(
                    x + last.map_or(0., |rr| rr.right() + gap),
                    start + last.map_or(suffix.size().y * 0.5, |rr| rr.center().y),
                )
            } else {
                pos2(x, start + best.size().y + suffix.size().y * 0.5)
            };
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
            let slide = self.overview_row_slide.value.clamp(0., 1.);

            let (now, pointer_down, enter_down, pointer_pressed) = ui.input(|input| {
                (
                    input.time,
                    input.pointer.primary_down(),
                    input.key_down(Key::Enter),
                    input.pointer.primary_pressed(),
                )
            });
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
            let show_seasons = !entries.is_empty();
            if !show_seasons {
                entries.extend(
                    self.episodes
                        .iter()
                        .filter(|episode| {
                            menu.season
                                .is_none_or(|season| episode.parent_index_number == Some(season))
                        })
                        .map(|episode| {
                            (
                                format!(
                                    "{:02}  {}",
                                    episode.index_number.unwrap_or(0),
                                    episode.name
                                ),
                                Action::Play(episode.clone(), true),
                            )
                        }),
                );
            }
            let available = r.bottom() - start - 22. * s;
            let (step, fade, scroll_id) = if show_seasons {
                let step = (126. * s).min(available);
                if step < 32. * s {
                    return a;
                }
                (step, 54. * s, ui.id().with("season-list-scroll"))
            } else {
                (
                    37. * s,
                    37. * s,
                    ui.id().with(("episode-list-scroll", menu.season)),
                )
            };
            let count = (available / step).floor().max(1.) as usize;
            menu.offset = menu_list_window(ui, "episode", entries.len(), count, menu.offset);
            let last_offset = entries.len().saturating_sub(count) as f32;
            let visual_offset =
                ui.ctx()
                    .animate_value_with_time(scroll_id, menu.offset as f32, 0.18);
            let expanded_menu = self
                .overview_row_menu
                .as_ref()
                .or(self.overview_row_menu_outgoing.as_ref())
                .and_then(|(_, item_id, index)| {
                    self.seasons
                        .iter()
                        .chain(&self.episodes)
                        .find(|item| item.id == *item_id)
                        .map(|item| (*index, Self::overview_row_actions(item)))
                });
            let viewport_height = available.max(step);
            let (expanded_index, action_height, panel_height, reveal) = expanded_menu
                .as_ref()
                .map_or((usize::MAX, 0., 0., 0.), |(index, options)| {
                    let height =
                        (32. * s).min((viewport_height - 24. * s).max(0.) / options.len() as f32);
                    let full_height = height * options.len() as f32;
                    let row_bottom = (*index as f32 + 1. - visual_offset) * step;
                    let reveal = (row_bottom + full_height - viewport_height).max(0.) * slide;
                    (*index, height, full_height * slide, reveal)
                });
            let list_bottom = start + viewport_height;
            for (i, (name, action)) in entries
                .into_iter()
                .enumerate()
                .skip(menu.offset)
                .take(count)
            {
                let pushed_down = if i > expanded_index { panel_height } else { 0. };
                let y = start + (i as f32 - visual_offset) * step - reveal + pushed_down;
                let rr = Rect::from_min_size(pos2(x, y), vec2(w, step));
                let visible =
                    rr.intersect(Rect::from_min_max(pos2(x, start), pos2(x + w, list_bottom)));
                if !visible.is_positive() {
                    continue;
                }
                let id = ("episode", i);
                let row_id = ui.id().with(id);
                let response = hit(ui, visible, id);
                let highlighted = self.overview_row_menu.as_ref().map_or_else(
                    || response.hovered(),
                    |(selected, _, _)| *selected == row_id,
                );
                let (cover, art, watched) = match &action {
                    Action::Season(Some(number)) => {
                        self.register_overview_submenu(ui, id, &action, t);
                        let height = step - 12. * s;
                        let cover = Rect::from_min_size(
                            rr.min + vec2(0., 6. * s),
                            vec2(height * 2. / 3., height),
                        );
                        let season = self
                            .seasons
                            .iter()
                            .find(|e| e.index_number == Some(*number))
                            .cloned();
                        let watched = season.as_ref().map_or_else(
                            || {
                                let mut episodes = self
                                    .episodes
                                    .iter()
                                    .filter(|e| e.parent_index_number == Some(*number))
                                    .peekable();
                                episodes.peek().is_some() && episodes.all(|e| e.user_data.played)
                            },
                            |season| season.user_data.played,
                        );
                        let art = season
                            .as_ref()
                            .and_then(|season| self.image(season, "Primary"))
                            .or_else(|| self.image(item, "Primary"));
                        (Some(cover), art, watched)
                    }
                    Action::Play(episode, _) => (None, None, episode.user_data.played),
                    _ => unreachable!("overview rows are seasons or episodes"),
                };
                let target = match &action {
                    Action::Season(Some(number)) => self
                        .seasons
                        .iter()
                        .find(|season| season.index_number == Some(*number)),
                    Action::Play(episode, _) => Some(episode),
                    _ => None,
                };
                if let Some(target) = target {
                    self.overview_row_targets
                        .push((row_id, target.id.clone(), i));
                }
                let (text_x, clip_x) = cover.map_or((rr.left(), rr.left()), |cover| {
                    (cover.right() + 16. * s, cover.right() + 8. * s)
                });
                list_fade(
                    p,
                    start,
                    list_bottom,
                    fade,
                    visual_offset > 0.001,
                    visual_offset < last_offset - 0.001,
                    |p, opacity| {
                        let alpha = t * opacity;
                        if let Some(cover) = cover {
                            if let Some(texture) = &art {
                                tex_fit(p, cover, texture, alpha);
                            } else {
                                p.rect_filled(cover, 0., white(alpha * 0.06));
                            }
                        }
                        let clipped = p.with_clip_rect(p.clip_rect().intersect(
                            Rect::from_min_max(pos2(clip_x, rr.top()), rr.right_bottom()),
                        ));
                        let position = pos2(text_x, rr.center().y);
                        let text_alpha = alpha * if highlighted { 1. } else { 0.78 };
                        if self.overview_row_menu.is_some() {
                            clipped.text(
                                position,
                                Align2::LEFT_CENTER,
                                &name,
                                FontId::proportional(23. * s),
                                white(text_alpha),
                            );
                        } else {
                            label(&clipped, position, &name, 23. * s, text_alpha, highlighted);
                        }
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
                                alpha,
                            );
                        }
                    },
                );
                if self.overview_row_menu.is_none() {
                    if response.clicked() {
                        self.overview_row_press = Some((row_id, now, pointer_pressed));
                    }
                    if let Some((_, since, pointer)) = self
                        .overview_row_press
                        .filter(|(pressed, _, _)| *pressed == row_id)
                    {
                        let down = if pointer { pointer_down } else { enter_down };
                        if !response.hovered() {
                            self.overview_row_press = None;
                        } else if now - since >= 0.35 {
                            if let Some(target) = target {
                                self.overview_row_press = None;
                                self.overview_row_menu = Some((row_id, target.id.clone(), i));
                                self.overview_menu_focus = None;
                                self.focus_pan = Vec2::ZERO;
                                ui.ctx().request_repaint();
                            } else if !down {
                                self.overview_row_press = None;
                                a = action;
                            }
                        } else if !down {
                            self.overview_row_press = None;
                            a = action;
                        } else {
                            ui.ctx()
                                .request_repaint_after_secs((0.35 - (now - since)) as f32);
                        }
                    }
                }
            }
            if let Some((index, options)) = expanded_menu {
                let interactive = self.overview_row_menu.is_some();
                if interactive {
                    self.overview_forward_targets.clear();
                    ui.ctx().data_mut(|d| {
                        let focus = d.get_temp_mut_or_default::<GestureFocus>(GestureFocus::id());
                        focus.targets.clear();
                        focus.menu_list = None;
                        if focus.selected.is_none_or(|id| {
                            !(0..options.len())
                                .any(|i| id == ui.id().with(("overview-row-action", i)))
                        }) {
                            focus.selected = Some(ui.id().with(("overview-row-action", 0)));
                        }
                    });
                }
                let left = x + 24. * s;
                let top = start + (index as f32 + 1. - visual_offset) * step - reveal;
                let clip = p.clip_rect().intersect(Rect::from_min_max(
                    pos2(x, top.max(start)),
                    pos2(x + w, (top + panel_height).min(list_bottom)),
                ));
                let painter = p.with_clip_rect(clip);
                for (i, (name, action)) in options.into_iter().enumerate() {
                    let rect = Rect::from_min_size(
                        pos2(left, top + i as f32 * action_height),
                        vec2((x + w - left).max(0.), action_height),
                    );
                    let visible = rect.intersect(clip);
                    if !visible.is_positive() {
                        continue;
                    }
                    let response =
                        interactive.then(|| hit(ui, visible, ("overview-row-action", i)));
                    paint::player_focus_label(
                        &painter,
                        rect.left_center(),
                        name,
                        19. * s,
                        t * slide,
                        response.as_ref().is_some_and(|hit| hit.hovered()),
                    );
                    if response.is_some_and(|hit| hit.clicked()) {
                        a = action;
                    }
                }
            }
            return a;
        }
        let y = start;
        let episode = (item.kind == "Series")
            .then(|| self.current_episode())
            .flatten();
        let [play, restart, favorite, _, watched] = Self::detail_labels(item, episode.as_ref());
        let actions = if item.kind == "Series" {
            let e = episode.as_ref();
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
                (format!("{play}{suffix}"), Action::Detail(0)),
                (format!("{restart}{suffix}"), Action::Detail(1)),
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
                (favorite.into(), Action::Detail(2)),
            ]
        } else {
            vec![
                (play.into(), Action::Detail(0)),
                (restart.into(), Action::Detail(1)),
                (favorite.into(), Action::Detail(2)),
                (watched.into(), Action::Detail(4)),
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
                    episode.as_ref()
                } else {
                    Some(item)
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
                    resume_ring(p, pos2(x, rr.center().y), 9. * s, resume, t);
                }
            }
        }
        a
    }

    fn overview_row_actions(target: &Item) -> Vec<(&'static str, Action)> {
        let [play, restart, favorite, _, watched] = Self::detail_labels(target, None);
        let mut options = vec![
            (watched, Action::ItemFlag(target.clone(), ItemFlag::Watched)),
            (
                favorite,
                Action::ItemFlag(target.clone(), ItemFlag::Favorite),
            ),
        ];
        if target.kind == "Episode" {
            options.push((play, Action::Play(target.clone(), true)));
            if target.user_data.playback_position_ticks > 0 {
                options.push((restart, Action::Play(target.clone(), false)));
            }
        }
        options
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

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

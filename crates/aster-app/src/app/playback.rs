//! Playback overlay rendering, controls, and session-level track preferences.

use super::{paint::player_focus_label, *};

impl App {
    pub(super) fn playback(&mut self, _ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        p.rect_filled(r, 0., Color32::BLACK);
        let Some(player) = &self.player else {
            return Action::Back;
        };
        if let Some(texture) = &player.texture {
            p.image(
                texture.id(),
                r,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        } else {
            centered(
                p,
                r,
                if let Some(error) = &player.error {
                    error.as_str()
                } else if player.loaded {
                    "playing audio…"
                } else {
                    "opening stream…"
                },
                28. * s,
                white(0.7),
            );
        }
        #[cfg(target_arch = "wasm32")]
        {
            let subtitles = player.subtitles();
            if !subtitles.is_empty() {
                p.text(
                    r.center_bottom() - vec2(0., 145. * s),
                    Align2::CENTER_BOTTOM,
                    subtitles,
                    FontId::proportional(27. * s),
                    Color32::WHITE,
                );
            }
        }
        let a = self.controls.value.clamp(0., 1.);
        if a < 0.03 {
            return Action::None;
        }
        gradient(
            p,
            Rect::from_min_size(r.min, vec2(r.width(), 125. * s)),
            black(0.8 * a),
            black(0.),
            false,
        );
        gradient(
            p,
            Rect::from_min_max(r.left_bottom() - vec2(0., 188. * s), r.right_bottom()),
            black(0.),
            black(0.94 * a),
            false,
        );
        let title = self
            .playback_item
            .as_ref()
            .map(|i| {
                if let Some(series) = &i.series_name {
                    format!(
                        "{series} — {} (S{}E{})",
                        i.name,
                        i.parent_index_number.unwrap_or(0),
                        i.index_number.unwrap_or(0)
                    )
                } else {
                    i.name.clone()
                }
            })
            .unwrap_or_default();
        label(p, r.min + vec2(36. * s, 36. * s), &title, 24. * s, a, false);
        let favorite = self
            .playback_item
            .as_ref()
            .is_some_and(|item| item.user_data.is_favorite);
        let labels = [
            "rewind",
            "previous",
            if player.paused { "play" } else { "pause" },
            "next",
            "forward",
            "volume",
            if favorite { "favorited" } else { "favorite" },
            "subtitles",
            "audio",
        ];
        let width = (r.width() - 72. * s) / labels.len() as f32;
        for (i, text) in labels.iter().enumerate() {
            let center = pos2(
                r.left() + 36. * s + width * (i as f32 + 0.5),
                r.bottom() - 65. * s,
            );
            let enabled = self.player_button_enabled(i);
            let focused = enabled && self.player_focus == i;
            let glow = focused && self.track_popup.is_none() && !self.volume_active;
            let halo = focus_glow(p, Id::new(("player-icon-glow", i)), glow);
            if halo > 0.001 {
                player_icon_glow(p, center, 25. * s, text, a * 0.32 * halo);
            }
            lucide_player_icon(
                p,
                center,
                25. * s,
                text,
                white(
                    a * if !enabled {
                        0.24
                    } else if focused {
                        1.
                    } else {
                        0.72
                    },
                ),
            );
            let caption = if i == 5 {
                format!("volume {:.0}%", player.volume)
            } else {
                text.to_string()
            };
            let size = 14. * s;
            let galley =
                p.layout_no_wrap(caption.clone(), FontId::proportional(size), Color32::WHITE);
            player_focus_label(
                p,
                center + vec2(-galley.size().x / 2., 32. * s),
                &caption,
                size,
                a * if enabled { 1. } else { 0.24 },
                glow,
            );
        }
        let pos = if self.scrub.active {
            self.scrub.target
        } else {
            player.position
        };
        let duration = player.duration;
        let track = Rect::from_min_max(
            pos2(r.left() + 36. * s, r.bottom() - 130. * s),
            pos2(r.right() - 36. * s, r.bottom() - 124. * s),
        );
        let seek_focused =
            self.player_focus == 9 && self.track_popup.is_none() && !self.volume_active;
        p.rect_filled(track, 3., white(a * if seek_focused { 0.48 } else { 0.3 }));
        let fraction = (pos / duration.max(0.01)).clamp(0., 1.) as f32;
        let progress =
            Rect::from_min_size(track.min, vec2(track.width() * fraction, track.height()));
        p.rect_filled(
            progress,
            3.,
            Color32::from_rgb(207, 53, 50).gamma_multiply(a),
        );
        let thumb = pos2(progress.right(), track.center().y);
        let thumb_radius = if self.scrub.active {
            8. * s
        } else if seek_focused {
            6. * s
        } else {
            4. * s
        };
        let seek_halo = focus_glow(p, Id::new("seek-thumb-glow"), seek_focused);
        if seek_halo > 0.001 {
            for i in (1..=5).rev() {
                p.circle_filled(
                    thumb,
                    thumb_radius + i as f32 * s,
                    white(a * 0.035 * seek_halo),
                );
            }
        }
        p.circle_filled(thumb, thumb_radius, white(a));
        if self.scrub.active {
            let w = (200. * s).min(r.width() - 24. * s).max(1.);
            let center = thumb.x.clamp(r.left() + w / 2., r.right() - w / 2.);
            let bottom = track.top() - 42. * s;
            let time_rect =
                Rect::from_center_size(pos2(center, bottom - 15. * s), vec2(w, 30. * s));
            p.rect_filled(time_rect, 5., black(0.9 * a));
            centered(p, time_rect, &clock_time(pos), 18. * s, white(a));
            if let Some((second, texture)) = &self.scrub.preview {
                if (*second - pos.floor() as i64).abs() <= 2 {
                    let h = w * texture.size()[1] as f32 / texture.size()[0].max(1) as f32;
                    let rect = Rect::from_min_size(
                        pos2(center - w / 2., time_rect.top() - h - 4. * s),
                        vec2(w, h),
                    );
                    p.image(
                        texture.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        white(a),
                    );
                }
            }
        }
        label(
            p,
            track.left_top() - vec2(0., 18. * s),
            &clock_time(pos),
            16. * s,
            a,
            false,
        );
        p.text(
            track.right_top() - vec2(0., 18. * s),
            Align2::RIGHT_CENTER,
            clock_time(duration),
            FontId::proportional(16. * s),
            white(a),
        );
        if let Some((subtitles, selected, rows)) = &self.track_popup {
            let count = rows.len().min(7);
            let first = selected
                .saturating_sub(3)
                .min(rows.len().saturating_sub(count));
            let anchor = r.left() + 36. * s + width * (if *subtitles { 7.5 } else { 8.5 });
            let menu_width = rows
                .iter()
                .map(|(_, text, _)| {
                    p.layout_no_wrap(text.clone(), FontId::proportional(17. * s), Color32::WHITE)
                        .size()
                        .x
                })
                .fold(140. * s, f32::max)
                + 60. * s;
            let panel = player_menu_rect(r, anchor, menu_width, (20. + count as f32 * 34.) * s, s);
            paint_player_popup(p, panel, s);
            let painter = p.with_clip_rect(panel);
            for (i, (_, text, active)) in rows.iter().enumerate().skip(first).take(count) {
                let pos = panel.min + vec2(16., 27. + (i - first) as f32 * 34.) * s;
                let focused = i == *selected;
                let icon = if *active { "square-check" } else { "square" };
                lucide_player_icon(
                    &painter,
                    pos + vec2(9. * s, 0.),
                    18. * s,
                    icon,
                    white(if focused || *active { 1. } else { 0.55 }),
                );
                player_focus_label(
                    &painter,
                    pos + vec2(28. * s, 0.),
                    text,
                    17. * s,
                    1.,
                    focused,
                );
            }
        }
        if self.volume_active {
            let anchor = r.left() + 36. * s + width * 5.5;
            let panel = player_menu_rect(r, anchor, 270. * s, 48. * s, s);
            paint_player_popup(p, panel, s);
            let fraction = (player.volume / 100.).clamp(0., 1.) as f32;
            let icon = if fraction == 0. {
                "mute"
            } else if fraction < 0.33 {
                "volume-low"
            } else if fraction < 0.67 {
                "volume-medium"
            } else {
                "volume"
            };
            lucide_player_icon(
                p,
                pos2(panel.left() + 24. * s, panel.center().y),
                22. * s,
                icon,
                Color32::WHITE,
            );
            let bar = Rect::from_min_max(
                pos2(panel.left() + 48. * s, panel.center().y - 2.5 * s),
                pos2(panel.right() - 66. * s, panel.center().y + 2.5 * s),
            );
            let x = bar.left() + bar.width() * fraction;
            p.rect_filled(bar, 3. * s, white(0.25));
            if fraction > 0. {
                p.rect_filled(
                    Rect::from_min_max(bar.min, pos2(x, bar.bottom())),
                    3. * s,
                    white(0.9),
                );
            }
            p.circle_filled(pos2(x, bar.center().y), 6. * s, Color32::WHITE);
            p.text(
                pos2(panel.right() - 14. * s, panel.center().y),
                Align2::RIGHT_CENTER,
                format!("{:.0}%", player.volume),
                FontId::proportional(15. * s),
                Color32::WHITE,
            );
        }
        Action::None
    }
}

fn clock_time(t: f64) -> String {
    let t = t.max(0.) as u64;
    if t >= 3600 {
        format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{:02}:{:02}", t / 60, t % 60)
    }
}

/// Preload the small set of icons used by the playback overlay.
pub(super) fn preload_player_icons(ctx: &Context) {
    fn load(ctx: &Context, name: &'static str, svg: &str) {
        let svg = svg.replace("currentColor", "white");
        let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default())
            .expect("valid Lucide SVG");
        let mut pixmap = resvg::tiny_skia::Pixmap::new(96, 96).unwrap();
        let transform = resvg::tiny_skia::Transform::from_scale(
            96. / tree.size().width(),
            96. / tree.size().height(),
        );
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        let pixels = pixmap
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| Color32::from_white_alpha(pixel[3]))
            .collect();
        let image = ColorImage {
            size: [96, 96],
            pixels,
        };
        let texture = ctx.load_texture(format!("lucide-{name}"), image, TextureOptions::LINEAR);
        ctx.data_mut(|data| data.insert_temp(Id::new(("lucide-player", name)), texture));
    }
    macro_rules! load {
        ($name:literal) => {
            load(
                ctx,
                $name,
                include_str!(concat!("../../../../assets/lucide/", $name, ".svg")),
            )
        };
    }
    load!("back");
    load!("rewind");
    load!("forward");
    load!("previous");
    load!("next");
    load!("play");
    load!("pause");
    load!("volume");
    load!("mute");
    load!("favorite");
    load!("favorited");
    load!("subtitles");
    load!("audio");
    // Lucide volume and volume-1, embedded for the slider's level indicator.
    load(
        ctx,
        "volume-low",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5 6 9H3v6h3l5 4V5z"/></svg>"#,
    );
    load(
        ctx,
        "volume-medium",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 5 6 9H3v6h3l5 4V5z"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/></svg>"#,
    );
    load(
        ctx,
        "check",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#,
    );
    // Lucide square and square-check (ISC), embedded to avoid extra downloads.
    load(
        ctx,
        "square",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/></svg>"#,
    );
    load(
        ctx,
        "square-check",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="m9 12 2 2 4-4"/></svg>"#,
    );
}
fn player_icon_texture(p: &Painter, name: &str) -> Option<TextureHandle> {
    p.ctx()
        .data(|data| data.get_temp(Id::new(("lucide-player", name))))
}

pub(super) fn lucide_player_icon(p: &Painter, center: Pos2, size: f32, name: &str, color: Color32) {
    if let Some(texture) = player_icon_texture(p, name) {
        p.image(
            texture.id(),
            Rect::from_center_size(center, Vec2::splat(size)),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            color,
        );
    }
}

fn paint_player_popup(p: &Painter, panel: Rect, s: f32) {
    let radius = (8. * s).round().clamp(0., 255.) as u8;
    let shadow = epaint::Shadow {
        offset: [0, (8. * s).round().clamp(0., 127.) as i8],
        blur: (28. * s).round().clamp(1., 255.) as u8,
        spread: 0,
        color: black(0.65),
    };
    p.add(shadow.as_shape(panel, radius));
    p.rect_filled(panel, radius, Color32::from_rgb(25, 25, 25));
}

fn player_menu_rect(r: Rect, anchor: f32, width: f32, height: f32, s: f32) -> Rect {
    let width = width.min(r.width() - 24. * s);
    let left = (anchor - width / 2.).clamp(r.left() + 12. * s, r.right() - 12. * s - width);
    Rect::from_min_size(
        pos2(left, r.bottom() - 92. * s - height),
        vec2(width, height),
    )
}

fn player_icon_glow(p: &Painter, center: Pos2, size: f32, name: &str, alpha: f32) {
    if let Some(texture) = player_icon_texture(p, name) {
        glow::icon(
            p,
            Rect::from_center_size(center, Vec2::splat(size)),
            &texture,
            alpha,
        );
    }
}

impl App {
    pub(super) fn ensure_player(&mut self, ctx: &Context) -> bool {
        if self.player.is_none() {
            let volume = platform::load::<f64>("volume.json")
                .filter(|volume| (0. ..=100.).contains(volume))
                .unwrap_or(100.);
            match player::Player::new(ctx, volume) {
                Ok(p) => self.player = Some(p),
                Err(e) => {
                    self.notify(e);
                    return false;
                }
            }
        }
        true
    }
    fn series_track_key(&self, subtitles: bool) -> Option<String> {
        let item = self.playback_item.as_ref()?;
        let series = item.series_id.as_ref()?;
        let user = &self.session.as_ref()?.user;
        serde_json::to_string(&(&self.server, user, series, subtitles)).ok()
    }
    fn track_preferences() -> HashMap<String, String> {
        platform::load("series-tracks.json").unwrap_or_default()
    }

    /// Save a track language for this user, server, series, and track type.
    pub(super) fn remember_track(&self, subtitles: bool, language: String) -> Result<(), String> {
        let Some(key) = self.series_track_key(subtitles) else {
            return Ok(());
        };
        let mut preferences = Self::track_preferences();
        preferences.insert(key, language);
        platform::save("series-tracks.json", &preferences)
    }
    pub(super) fn restore_series_tracks(&self) {
        let Some(p) = &self.player else {
            return;
        };
        let preferences = Self::track_preferences();
        for subtitles in [false, true] {
            if let Some(language) = self
                .series_track_key(subtitles)
                .and_then(|key| preferences.get(&key))
            {
                if p.restore_language(subtitles, language) {
                    continue;
                }
            }
            for language in &self.language_priorities[subtitles as usize] {
                let matched = p.restore_language(subtitles, language)
                    || self
                        .languages
                        .iter()
                        .find(|entry| entry.matches(language))
                        .is_some_and(|entry| {
                            std::iter::once(&entry.three_letter_iso_language_name)
                                .chain(std::iter::once(&entry.two_letter_iso_language_name))
                                .chain(entry.three_letter_iso_language_names.iter())
                                .any(|alias| {
                                    !alias.is_empty() && p.restore_language(subtitles, alias)
                                })
                        });
                if matched {
                    break;
                }
            }
        }
    }
    pub(super) fn begin_play(&mut self, ctx: &Context, item: Item, resume: bool) {
        let Some(api) = self.session.clone() else {
            return;
        };
        let Ok(url) = api.stream(&item) else {
            self.notify("Unable to create stream URL");
            return;
        };
        if !self.ensure_player(ctx) {
            return;
        }
        let start = if resume {
            item.user_data.playback_position_ticks as f64 / 10_000_000.
        } else {
            0.
        };
        let result = self.player.as_mut().unwrap().load(&url, start, false);
        match result {
            Ok(()) => {
                self.from_player = self.page;
                self.playback_pan = Vec2::ZERO;
                self.playback_axis = None;
                self.player_focus = 2;
                self.track_popup = None;
                self.volume_active = false;
                self.scrub.active = false;
                self.scrub.resume = false;
                self.page = Page::Playing;
                self.playback_item = Some(item);
                self.reported_start = false;
                self.report_at = self.clock;
                self.last_touch = self.clock;
                self.controls.set(1.);
                self.trailer.set(0.);
            }
            Err(e) => self.notify(e),
        }
    }
    fn adjacent_item(&self, direction: i32) -> Option<&Item> {
        let current = self.playback_item.as_ref()?;
        let index = self.episodes.iter().position(|e| e.id == current.id)?;
        let next = index as i32 + direction;
        if next < 0 {
            return None;
        }
        self.episodes.get(next as usize)
    }
    pub(super) fn player_button_enabled(&self, index: usize) -> bool {
        match index {
            1 => self.adjacent_item(-1).is_some(),
            3 => self.adjacent_item(1).is_some(),
            _ => true,
        }
    }
    pub(super) fn adjacent_episode(&mut self, ctx: &Context, direction: i32) {
        let Some(item) = self.adjacent_item(direction).cloned() else {
            return;
        };
        let from = self.from_player;
        self.exit_play();
        self.begin_play(ctx, item, false);
        self.from_player = from;
    }
    pub(super) fn report(&self, event: &'static str) {
        if let (Some(api), Some(item), Some(p)) = (
            self.session.clone(),
            self.playback_item.clone(),
            self.player.as_ref(),
        ) {
            let report = (api, item, event, p.position, p.paused);
            #[cfg(not(target_arch = "wasm32"))]
            let _ = self.report_tx.send(report);
            #[cfg(target_arch = "wasm32")]
            {
                let reports = self.reports.clone();
                let start_worker = {
                    let mut queue = reports.borrow_mut();
                    queue.push_back(report);
                    // Start one worker when the queue transitions from idle to nonempty.
                    queue.len() == 1
                };
                if start_worker {
                    let context = self.context.clone();
                    let tx = self.tx.clone();
                    wasm_bindgen_futures::spawn_local(async move {
                        loop {
                            let next = reports.borrow().front().cloned();
                            let Some((api, item, event, position, paused)) = next else {
                                break;
                            };
                            let result = api.report(event, &item, position, paused).await;
                            reports.borrow_mut().pop_front();
                            let _ = tx.send(Reply::Notice(result));
                            context.request_repaint();
                        }
                    });
                }
            }
        }
    }
    pub(super) fn stop_video(&mut self) {
        if let Some(p) = &mut self.player {
            p.stop();
        }
        self.trailer.target = 0.;
    }
    pub(super) fn exit_play(&mut self) {
        if self.reported_start {
            self.report("stop");
        }
        if let (Some(item), Some(p)) = (&self.playback_item, &self.player) {
            let id = item.id.clone();
            let ticks = (p.position * 10_000_000.) as i64;
            for x in self
                .items
                .iter_mut()
                .chain(self.episodes.iter_mut())
                .chain(self.resume.items.iter_mut())
                .chain(self.selected.iter_mut())
            {
                if x.id == id {
                    x.user_data.playback_position_ticks = ticks;
                    if p.duration > 0. {
                        x.run_time_ticks = Some((p.duration * 10_000_000.) as i64);
                    }
                }
            }
        }
        self.stop_video();
        self.playback_item = None;
        self.page = self.from_player;
        self.trailer_requested = true;
    }
    pub(super) fn finish_scrub(&mut self, commit: bool) {
        if !self.scrub.active {
            return;
        }
        self.scrub.active = false;
        self.scrub.generation = self.scrub.generation.wrapping_add(1);
        self.scrub.preview = None;
        if commit {
            if let Some(p) = &mut self.player {
                p.seek(self.scrub.target);
            }
        }
        // Resume only when scrubbing temporarily paused a previously playing video.
        if std::mem::take(&mut self.scrub.resume) {
            if let Some(p) = &mut self.player {
                if p.cmd(&["set", "pause", "no"]).is_ok() {
                    p.paused = false;
                }
            }
        }
        self.playback_pan = Vec2::ZERO;
    }
}

pub(super) struct ScrubState {
    pub(super) active: bool,
    pub(super) resume: bool,
    pub(super) target: f64,
    pub(super) generation: u64,
    pub(super) pending: bool,
    pub(super) requested: Option<i64>,
    pub(super) preview: Option<(i64, TextureHandle)>,
    pub(super) changed: f32,
}

impl Default for ScrubState {
    fn default() -> Self {
        Self {
            active: false,
            resume: false,
            target: 0.,
            generation: 0,
            pending: false,
            requested: None,
            preview: None,
            changed: 0.,
        }
    }
}

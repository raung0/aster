use super::*;

impl App {
    pub(super) fn start_page_transition(&mut self, from: Page) {
        fn depth(page: Page) -> i32 {
            match page {
                Page::Login => 0,
                Page::Menu => 1,
                Page::Grid | Page::Settings | Page::ContinueWatching => 2,
                Page::Detail | Page::Filter | Page::KeyboardTest => 3,
                Page::Overview => 4,
                Page::Playing => 5,
            }
        }
        self.outgoing_back = self.back_commit.take();
        if (from == Page::Menu && self.page.is_menu_submenu())
            || (self.page == Page::Menu && from.is_menu_submenu())
        {
            self.page_scale.set(1.);
            self.scenes.outgoing.clear();
            self.outgoing_back = None;
            return;
        }
        let forward = depth(self.page) > depth(from);
        if forward {
            self.scenes.parents.push((from, self.scenes.last.clone()));
            if self.scenes.parents.len() > 8 {
                self.scenes.parents.remove(0);
            }
        } else if let Some(i) = self
            .scenes
            .parents
            .iter()
            .rposition(|(page, _)| *page == self.page)
        {
            self.scenes.parents.truncate(i);
        }
        // Grid/detail and filters share the live grid, not two page snapshots.
        if matches!(
            (from, self.page),
            (Page::Grid, Page::Detail)
                | (Page::Detail, Page::Grid)
                | (Page::Grid, Page::Filter)
                | (Page::Filter, Page::Grid)
                | (Page::Detail, Page::Overview)
                | (Page::Overview, Page::Detail)
        ) {
            if from == Page::Overview && self.page == Page::Detail {
                if let Some((_, start)) = self.outgoing_back {
                    self.overview.set(1. - start);
                    self.overview.target = 0.;
                    self.overview.velocity = 0.;
                }
            }
            self.outgoing_back = None;
            self.page_scale.set(1.);
            self.scenes.outgoing.clear();
            return;
        }
        self.page_forward = depth(self.page) > depth(from);
        self.scenes.outgoing_page = from;
        self.scenes.outgoing = std::mem::take(&mut self.scenes.last);
        self.page_scale
            .set(self.outgoing_back.map_or(0., |(_, start)| start));
        self.page_scale.target = 1.;
    }
    fn capture_scene(&mut self, ctx: &Context, layer: LayerId, scene_start: usize) {
        self.scenes.last.clear();
        ctx.graphics(|g| {
            if let Some(list) = g.get(layer) {
                self.scenes
                    .last
                    .shapes
                    .extend(list.all_entries().skip(scene_start).cloned());
            }
        });
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((_, texture)) = &self.controller_qr {
            self.scenes.last.textures.push(texture.clone());
        }
        self.scenes
            .last
            .textures
            .extend(self.artwork.textures_used_at(self.clock));
        self.scenes
            .last
            .textures
            .extend(self.preview.iter().cloned());
        self.scenes
            .last
            .textures
            .extend(self.preview_previous.iter().cloned());
        self.scenes.last.textures.extend(
            self.scrub
                .preview
                .iter()
                .map(|(_, texture)| texture.clone()),
        );
        if let Some(texture) = self
            .player
            .as_ref()
            .and_then(|player| player.texture.clone())
        {
            self.scenes.last.textures.push(texture);
        }
    }

    fn animate(&mut self, ctx: &Context, dt: f32, screen: Rect) {
        self.detail.target = if matches!(self.page, Page::Detail | Page::Overview) {
            1.
        } else {
            0.
        };
        self.overview.target = if self.page == Page::Overview { 1. } else { 0. };
        if !self.sheet_drag {
            self.sheet.target = if self.page == Page::Filter { 1. } else { 0. };
        }
        if let Some(i) = self.pending_open {
            if self.page == Page::Grid
                && (self.x.value - self.x.target).abs() < 0.025
                && (self.y.value - self.y.target).abs() < 0.025
            {
                self.pending_open = None;
                self.open(ctx, i);
            }
        }
        if self.page == Page::Detail && self.detail.value > 0.97 {
            self.load_trailer(ctx);
        }
        if let Some(p) = &mut self.player {
            if self.page == Page::Playing || self.page == Page::Detail {
                let pixels = ctx.pixels_per_point();
                p.tick(
                    (screen.width() * pixels) as usize,
                    (screen.height() * pixels) as usize,
                );
            }
            if self.page == Page::Detail {
                self.trailer.target = if p.texture.is_some() && p.loaded {
                    0.76
                } else {
                    0.
                };
            }
        }
        if self.page == Page::Playing {
            self.controls.target = if self.clock - self.last_touch < 3.5
                || self.scrub.active
                || self.volume_active
                || self.track_popup.is_some()
                || self.player.as_ref().is_some_and(|p| p.paused)
            {
                1.
            } else {
                0.
            };
            let loaded = self.player.as_ref().is_some_and(|p| p.loaded);
            if loaded && !self.reported_start {
                self.restore_series_tracks();
                self.reported_start = true;
                self.report("start");
            }
            if loaded && self.clock - self.report_at > 10. {
                self.report_at = self.clock;
                self.report("progress");
            }
            if self.player.as_ref().is_some_and(|p| p.ended) {
                let error = self.player.as_mut().and_then(|p| p.error.take());
                self.exit_play();
                if let Some(e) = error {
                    self.notify(e);
                }
            }
        }
        if !self.sheet_drag {
            self.sheet.update_slide(dt, 18.);
        }
        for (s, r) in [
            (&mut self.x, 16.),
            (&mut self.y, 16.),
            (&mut self.zoom, 13.),
            (&mut self.detail_zoom, 13.),
            (&mut self.trailer, 3.),
            (&mut self.controls, 10.),
        ] {
            s.update(dt, r);
        }
        self.detail.update_slide(dt, 10.);
        self.overview.update_slide(dt, 9.);
        if self.overview_menu_drag.is_none() {
            self.overview_menu_slide.update_slide(dt, 16.);
        }
        if self.overview_menu_slide.value >= 0.999 && self.overview_menu_drag.is_none() {
            self.overview_menu_outgoing = None;
            if std::mem::take(&mut self.overview_back_queued) && self.page == Page::Overview {
                self.back(ctx);
            }
        }
    }
}

pub(super) fn scene_scale(viewport: Rect, scale: f32) -> emath::TSTransform {
    emath::TSTransform::new(viewport.center().to_vec2() * (1. - scale), scale)
}
fn paint_scene(
    p: &Painter,
    viewport: Rect,
    scene: &[epaint::ClippedShape],
    scale: f32,
    opacity: f32,
) {
    let transform = scene_scale(viewport, scale);
    let mut overlay = p.clone();
    overlay.set_opacity(opacity);
    for entry in scene {
        let clip = (transform * entry.clip_rect).intersect(viewport);
        if clip.is_positive() {
            let mut shape = entry.shape.clone();
            shape.transform(transform);
            let painter = overlay.with_clip_rect(clip);
            if let Shape::Callback(callback) = &shape {
                if glow::replay(&painter, callback) {
                    continue;
                }
            }
            painter.add(shape);
        }
    }
}
impl eframe::App for App {
    #[cfg(not(target_arch = "wasm32"))]
    fn raw_input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        if let Some(phone) = &mut self.phone {
            phone.read(ctx, input, &mut self.gesture);
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn raw_input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        if let Some(lock) = &self.pointer_lock {
            lock.update_input(ctx, input);
        }
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        glow::prune(ctx);
        let now = Instant::now();
        let elapsed = (now - self.last).as_secs_f32();
        let dt = ctx.input(|input| input.stable_dt).min(0.1);
        self.last = now;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let focused = ctx.input(|i| i.focused);
            ctx.set_cursor_icon(CursorIcon::None);
            if focused {
                if !self.cursor_focused {
                    ctx.send_viewport_cmd(ViewportCommand::CursorVisible(false));
                }
                if !self.cursor_focused || now >= self.cursor_retry_at {
                    ctx.send_viewport_cmd(ViewportCommand::CursorGrab(
                        egui::viewport::CursorGrab::Locked,
                    ));
                    self.cursor_retry_at = now + std::time::Duration::from_millis(250);
                }
            } else if self.cursor_focused {
                ctx.send_viewport_cmd(ViewportCommand::CursorGrab(
                    egui::viewport::CursorGrab::None,
                ));
                ctx.send_viewport_cmd(ViewportCommand::CursorVisible(true));
            }
            self.cursor_focused = focused;
            if focused {
                ctx.request_repaint_after(self.cursor_retry_at.saturating_duration_since(now));
            }
        }
        self.clock += elapsed;
        let old_scope = (self.page, self.keyboard_state.visible);
        self.replies(ctx);
        self.controls_input(ctx, dt);
        #[cfg(not(target_arch = "wasm32"))]
        self.animate_controller_popup(dt);
        if self.page == Page::Playing
            && self.scrub.active
            && !self.scrub.pending
            && self.clock - self.scrub.changed >= 0.12
        {
            let second = self.scrub.target.floor() as i64;
            if self.scrub.requested != Some(second) {
                if let (Some(api), Some(item)) = (self.session.clone(), self.playback_item.clone())
                {
                    self.scrub.requested = Some(second);
                    self.scrub.pending = true;
                    let generation = self.scrub.generation;
                    self.job(ctx, async move {
                        Reply::ScrubPreview(
                            generation,
                            second,
                            api.trickplay_preview(&item.id, second).await.map(|img| {
                                ColorImage::from_rgba_unmultiplied(
                                    [img.width() as usize, img.height() as usize],
                                    img.as_raw(),
                                )
                            }),
                        )
                    });
                }
            }
        }
        self.warm_menu(ctx);
        if !self.forward_drag {
            self.forward_preview.update_slide(dt, 18.);
        }
        if old_scope != (self.page, self.keyboard_state.visible) {
            ctx.data_mut(|d| d.remove::<GestureFocus>(GestureFocus::id()));
            self.focus_pan = Vec2::ZERO;
        }
        self.animate(ctx, dt, ctx.screen_rect());
        self.keyboard_state.slide.target = if self.keyboard_state.visible { 1. } else { 0. };
        self.keyboard_state.slide.update_slide(dt, 18.);
        if old_scope != (self.page, self.keyboard_state.visible) {
            ctx.data_mut(|d| d.remove::<GestureFocus>(GestureFocus::id()));
        }
        if old_scope.0 != self.page {
            ctx.data_mut(|d| d.remove::<(Id, f32)>(Id::new("menu-marquee")));
        }
        if old_scope.0 != self.page || self.back_commit.is_some() {
            self.start_page_transition(old_scope.0);
        }
        self.page_scale.update_slide(dt, 13.);
        if !self.back_tracking {
            self.back_preview.update_slide(dt, 18.);
        }
        let preview = self.back_preview.value.clamp(0., 1.);
        let submenu_forward = (self.page == Page::Menu && self.forward_preview.value > 0.001)
            .then(|| self.menu_submenu_at(self.menu_index))
            .flatten();
        if self.page.is_menu_submenu() {
            self.menu_submenu_page = self.page;
            if old_scope.0 == Page::Playing {
                self.menu_submenu_slide.set(1.);
                self.menu_submenu_y.set(0.);
            }
        } else if let Some(page) = submenu_forward {
            self.menu_submenu_page = page;
        }
        self.quit_slide.target = if self.quit_open { 1. } else { 0. };
        if self.page == Page::Menu && !self.quit_open && self.back_tracking {
            self.quit_slide.value = preview;
            self.quit_slide.velocity = 0.;
        } else if self.quit_swipe.is_none() {
            self.quit_slide.update_slide(dt, 16.);
        }
        self.quit_scroll.target = self.quit_index as f32;
        self.quit_scroll.update(dt, 18.);
        self.menu_scroll.target = self.menu_index as f32;
        self.menu_scroll.update(dt, 18.);
        self.settings_scroll.update(dt, 18.);
        self.resume.scroll.target = self.resume.index as f32;
        self.resume.scroll.update(dt, 18.);
        if self.language_menu.is_some() && self.language_child.is_none() {
            self.language_parent_scroll.target = self.language_index as f32;
        }
        self.language_parent_scroll.update(dt, 18.);
        self.language_scroll.update(dt, 18.);
        if self.controller_open {
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.language_parent_scroll.target = self.controller_selected as f32;
            }
        }
        let submenu_open =
            self.language_menu.is_some() || self.controller_open || self.developer_open;
        self.language_slide.target = if submenu_open { 1. } else { 0. };
        let dragging_child = (self.settings_forward_swipe.is_some()
            && self.language_menu.is_some())
            || (self.settings_back_swipe.is_some() && (self.language_child.is_some()));
        let dragging_submenu =
            self.settings_forward_swipe.is_some() || self.settings_back_swipe.is_some();
        if !dragging_submenu || dragging_child {
            self.language_slide.update_slide(dt, 16.);
        }
        self.language_child_slide.target = if self.language_child.is_some() {
            1.
        } else {
            0.
        };
        if !dragging_child {
            self.language_child_slide.update_slide(dt, 16.);
        }
        self.menu_submenu_slide.target = if self.page.is_menu_submenu() { 1. } else { 0. };
        if self.page.is_menu_submenu() && self.back_tracking {
            self.menu_submenu_slide.value = 1. - preview;
            self.menu_submenu_slide.velocity = 0.;
        } else if submenu_forward.is_some() {
            self.menu_submenu_slide.value = self.forward_preview.value;
            self.menu_submenu_slide.velocity = self.forward_preview.velocity;
        } else {
            self.menu_submenu_slide.update_slide(dt, 16.);
        }
        let menu_submenu_open = self.page.is_menu_submenu() || submenu_forward.is_some();
        if menu_submenu_open
            && self.menu_submenu_y.target < 0.
            && self.menu_submenu_y.value <= -0.99
        {
            self.menu_submenu_y.set(1.);
        }
        self.menu_submenu_y.target = if menu_submenu_open {
            0.
        } else if self.menu_submenu_y.target == 1. {
            1.
        } else {
            -1.
        };
        self.menu_submenu_y.update_slide(dt, 16.);
        if self.page.is_menu_submenu() && self.back_tracking {
            self.menu_submenu_y.value = -preview;
            self.menu_submenu_y.velocity = 0.;
        } else if submenu_forward.is_some() {
            self.menu_submenu_y.value = 1. - self.forward_preview.value;
            self.menu_submenu_y.velocity = -self.forward_preview.velocity;
        }
        // Preview the next column without changing the committed navigation state.
        if self.settings_forward_swipe.is_some() {
            if let Some(sub) = self.language_menu {
                self.language_child_exit_rows =
                    if self.language_index == self.language_priorities[sub as usize].len() {
                        let mut rows = self.language_choices(sub);
                        rows.push("cancel".into());
                        rows
                    } else {
                        vec!["remove".into(), "cancel".into()]
                    };
                self.language_child_exit_index = 0;
                self.language_child_exit_scroll = 0.;
            } else {
                if self.settings_column_kind == SettingsColumn::Language {
                    let sub = self.settings_scroll.target as usize == 4;
                    self.language_exit_rows = self.language_rows(sub);
                    self.language_exit_index = self.language_focus[sub as usize]
                        .min(self.language_exit_rows.len().saturating_sub(1));
                }
            }
        }
        // Shared-grid transitions use the original live layout, not a second zoom.
        if preview > 0. && self.page == Page::Detail && !self.keyboard_state.visible {
            self.detail.value = 1. - preview;
            self.detail.velocity = 0.;
        }
        if preview > 0.
            && self.page == Page::Overview
            && !self.browsing
            && !self.keyboard_state.visible
        {
            self.overview.value = 1. - preview;
            self.overview.velocity = 0.;
        }
        if preview > 0. && self.page == Page::Filter && !self.keyboard_state.visible {
            self.sheet.value = 1. - preview;
            self.sheet.velocity = 0.;
        }
        if self.page == Page::Grid && self.forward_preview.value > 0.001 {
            self.detail.value = self.forward_preview.value;
            self.detail.velocity = self.forward_preview.velocity;
        }
        if self.page == Page::Detail && (self.forward_drag || self.forward_preview.value > 0.001) {
            self.overview.value = self.forward_preview.value;
            self.overview.velocity = self.forward_preview.velocity;
        }
        self.update_resume_art();
        let drawn_scope = (self.page, self.keyboard_state.visible);
        CentralPanel::default()
            .frame(Frame::NONE.fill(Color32::BLACK))
            .show(ctx, |ui| {
                let viewport = ui.max_rect();
                let progress = self.page_scale.value.clamp(0., 1.);
                let scale = if self.page_forward {
                    0.84 + 0.16 * progress
                } else {
                    1.16 - 0.16 * progress
                };
                // Layout at the final size; zoom the paint layer, not the fonts.
                let r = viewport;
                let s = (r.height() / 810.).min(r.width() / 1100.).max(0.35);
                let layer = LayerId::new(Order::Middle, Id::new("aster-page-scene"));
                let p = ctx.layer_painter(layer).with_clip_rect(viewport);
                self.paint_live_background(&p, viewport, self.page, 1., 1.);
                let scene_start =
                    ctx.graphics(|g| g.get(layer).map_or(0, |list| list.all_entries().count()));
                if !has_constellation(self.page) {
                    p.rect_filled(viewport, 0., Color32::BLACK);
                }
                ui.ctx().data_mut(|d| {
                    let key = GestureFocus::id();
                    let f = d.get_temp_mut_or_default::<GestureFocus>(key);
                    f.enabled = !self.keyboard_state.visible
                        && matches!(
                            self.page,
                            Page::Login
                                | Page::Filter
                                | Page::Overview
                                | Page::Settings
                                | Page::KeyboardTest
                        );
                    f.targets.clear();
                    f.menu_list = None;
                });
                let mut a = match self.page {
                    Page::Login => self.login_ui(ui, &p, r, s),
                    Page::Menu | Page::Settings | Page::ContinueWatching => {
                        let t = self.menu_submenu_slide.value.clamp(0., 1.);
                        let active = self.page.is_menu_submenu();
                        let font = FontId::proportional(MENU_FONT_SIZE * s);
                        let width = |text: &str| {
                            p.layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE)
                                .size()
                                .x
                        };
                        let menu_width = self
                            .libraries
                            .iter()
                            .map(|lib| width(&lib.name.to_lowercase()))
                            .chain(MENU_SUBMENUS.map(|(_, label)| width(label)))
                            .fold(0.0_f32, f32::max);
                        let settings_width = [
                            format!("server: {}", self.server),
                            format!(
                                "background trailers: {}",
                                if self.autoplay_trailer { "on" } else { "off" }
                            ),
                            format!(
                                "invert grid movement: {}",
                                if self.invert_grid_pan { "on" } else { "off" }
                            ),
                            "preferred audio".into(),
                            "preferred subtitles".into(),
                            "toggle fullscreen".into(),
                            "quit aster".into(),
                            "sign out".into(),
                        ]
                        .iter()
                        .map(|x| width(x))
                        .fold(0.0_f32, f32::max)
                        .min(r.width() * 0.55);
                        let l = self.language_slide.value.clamp(0., 1.);
                        let c = self.language_child_slide.value.clamp(0., 1.);
                        let gap = 24. * s;
                        if let Some(sub) = self.language_menu {
                            self.language_exit_rows = self.language_rows(sub);
                            self.language_exit_index = if self.language_child.is_some() {
                                self.language_focus[sub as usize]
                            } else {
                                self.language_index
                            };
                            if self.language_child.is_some() {
                                self.language_child_exit_rows = self.language_child_rows(sub);
                                self.language_child_exit_index = self.language_index;
                                self.language_child_exit_scroll = self.language_scroll.value;
                            }
                        }
                        let parent_rows = self.language_exit_rows.clone();
                        let parent_width = parent_rows
                            .iter()
                            .map(|x| width(Self::language_label(x)))
                            .fold(0.0_f32, f32::max);
                        let shift = l * (menu_width + gap) + c * (settings_width + gap);
                        let q = self.quit_slide.value.clamp(0., 1.);
                        let quit_width = width("quit?").max(width("yes")).max(width("no")) + gap;
                        let base = self.menu_with_slide(
                            ui,
                            &p.with_clip_rect(r),
                            r.translate(vec2(-shift + q * (quit_width + 38. * s), 0.)),
                            s,
                            t.max(q),
                        );
                        if q > 0.001 {
                            let x = r.left() + 65. * s - (1. - q) * quit_width;
                            let y = r.center().y - self.quit_scroll.value * MENU_ROW_HEIGHT * s;
                            let painter = p.with_clip_rect(r);
                            label(
                                &painter,
                                pos2(x, y - MENU_ROW_HEIGHT * s),
                                "quit?",
                                MENU_FONT_SIZE * s,
                                q * 0.78,
                                false,
                            );
                            for (i, text) in ["yes", "no"].iter().enumerate() {
                                label(
                                    &painter,
                                    pos2(x, y + i as f32 * MENU_ROW_HEIGHT * s),
                                    text,
                                    MENU_FONT_SIZE * s,
                                    q,
                                    self.quit_open && self.quit_index == i,
                                );
                            }
                        }
                        let split = r.left() + (65. - 38. * t) * s + menu_width + gap - shift;
                        let panel_origin =
                            pos2(split, r.top() + self.menu_submenu_y.value * r.height());
                        if (t > 0.001 || active) && self.menu_submenu_page == Page::ContinueWatching
                        {
                            let panel = Rect::from_min_size(
                                panel_origin,
                                vec2((r.right() - split - gap).max(0.), r.height()),
                            );
                            self.continue_watching(&p.with_clip_rect(r.intersect(panel)), panel, s);
                            base
                        } else if t > 0.001 || active {
                            let lx = split + settings_width + gap;
                            let cx = lx + parent_width + gap;
                            let panel =
                                Rect::from_min_size(panel_origin, vec2(settings_width, r.height()));
                            let painter = p.with_clip_rect(r.intersect(Rect::from_min_max(
                                pos2(split, r.top()),
                                pos2(lx - gap, r.bottom()),
                            )));
                            let result = self.settings(ui, &painter, panel, s);
                            if submenu_open || l > 0.001 {
                                let child = self.language_child.is_some();
                                let index = self.language_exit_index;
                                let scroll = if self.language_menu.is_none()
                                    && self.settings_forward_swipe.is_some()
                                {
                                    index as f32
                                } else {
                                    self.language_parent_scroll.value
                                };
                                let parent_exiting = self.settings_back_swipe.is_some() && !child
                                    || !submenu_open && self.settings_forward_swipe.is_none();
                                let lp = Rect::from_min_size(
                                    pos2(
                                        lx,
                                        r.top()
                                            + if parent_exiting { l - 1. } else { 1. - l }
                                                * r.height(),
                                    ),
                                    vec2(parent_width, r.height()),
                                );
                                match self.settings_column_kind {
                                    SettingsColumn::Language => self.menu_column(
                                        &p.with_clip_rect(r),
                                        lp,
                                        s,
                                        parent_rows.iter().map(|code| Self::language_label(code)),
                                        scroll,
                                        index,
                                        self.language_menu.is_some() && !child,
                                        1. - 0.65 * c,
                                    ),
                                    #[cfg(not(target_arch = "wasm32"))]
                                    SettingsColumn::Controller => self.menu_column(
                                        &p.with_clip_rect(r),
                                        lp,
                                        s,
                                        self.controller_rows(),
                                        self.language_parent_scroll.value,
                                        self.controller_selected,
                                        self.controller_open && !self.controller_popup_open(),
                                        1.,
                                    ),
                                    SettingsColumn::Developer => self.menu_column(
                                        &p.with_clip_rect(r),
                                        lp,
                                        s,
                                        std::iter::once("soft keyboard test"),
                                        0.,
                                        0,
                                        self.developer_open,
                                        1.,
                                    ),
                                }
                                if child || c > 0.001 {
                                    let index = self.language_child_exit_index;
                                    let scroll = if child {
                                        self.language_scroll.value
                                    } else {
                                        self.language_child_exit_scroll
                                    };
                                    let child_exiting = self.settings_back_swipe.is_some() && child
                                        || !child && self.settings_forward_swipe.is_none();
                                    let cp = Rect::from_min_size(
                                        pos2(
                                            cx,
                                            r.top()
                                                + if child_exiting { c - 1. } else { 1. - c }
                                                    * r.height(),
                                        ),
                                        vec2((r.right() - cx).max(1.), r.height()),
                                    );
                                    // Move the entire scroll viewport, not an unbounded list of labels.
                                    self.menu_column(
                                        &p.with_clip_rect(r.intersect(cp)),
                                        cp,
                                        s,
                                        self.language_child_exit_rows
                                            .iter()
                                            .map(|code| Self::language_label(code)),
                                        scroll,
                                        index,
                                        child,
                                        1.,
                                    );
                                }
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            let result = if self.controller_qr.is_some() {
                                let popup = self.controller_popup(ui, &p, r, s);
                                if self.controller_popup_open() {
                                    popup
                                } else {
                                    result
                                }
                            } else {
                                result
                            };
                            if active {
                                result
                            } else {
                                base
                            }
                        } else {
                            base
                        }
                    }
                    Page::Grid => {
                        let base = self.grid(ui, &p, r, s);
                        if self.detail.value > 0.001 && self.selected.is_some() {
                            self.detail_panel(ui, &p, r, s);
                        }
                        if self.sheet.value > 0.001 {
                            self.filter_ui(ui, &p, r, s);
                            Action::None
                        } else {
                            base
                        }
                    }
                    Page::Detail => {
                        self.grid(ui, &p, r, s);
                        let action = self.detail_panel(ui, &p, r, s);
                        if self.overview.value > 0.001 {
                            self.overview_ui(ui, &p, r, s);
                            Action::None
                        } else {
                            action
                        }
                    }
                    Page::Overview => {
                        self.grid(ui, &p, r, s);
                        // The detail panel is only a visual background here.
                        // Its hidden actions must not enter the overview focus graph.
                        let key = GestureFocus::id();
                        let enabled = ui.ctx().data_mut(|d| {
                            let f = d.get_temp_mut_or_default::<GestureFocus>(key);
                            std::mem::replace(&mut f.enabled, false)
                        });
                        self.detail_panel(ui, &p, r, s);
                        ui.ctx().data_mut(|d| {
                            d.get_temp_mut_or_default::<GestureFocus>(key).enabled =
                                enabled && self.overview.value > 0.999;
                        });
                        self.overview_ui(ui, &p, r, s)
                    }
                    Page::Filter => {
                        self.grid(ui, &p, r, s);
                        if self.sheet_drag || self.sheet.value < 0.98 {
                            ui.ctx().data_mut(|d| {
                                let key = GestureFocus::id();
                                let f = d.get_temp_mut_or_default::<GestureFocus>(key);
                                f.enabled = false;
                            });
                            self.filter_ui(ui, &p, r, s);
                            Action::None
                        } else {
                            self.filter_ui(ui, &p, r, s)
                        }
                    }
                    Page::KeyboardTest => {
                        let rr = Rect::from_center_size(
                            pos2(
                                r.center().x,
                                r.top()
                                    + (r.height()
                                        - ((58. * s).min(r.height() * 0.075) * 5. + 7. * s)
                                        - 16. * s)
                                        / 2.,
                            ),
                            vec2((900. * s).min(r.width() * 0.88), 60. * s),
                        );
                        p.rect_filled(rr, 12. * s, Color32::from_rgb(24, 24, 27));
                        let field_painter = p.with_clip_rect(rr.shrink(14. * s));
                        input_text(
                            &field_painter,
                            rr.left_center() + vec2(20. * s, 0.),
                            &self.keyboard_state.test_text,
                            26. * s,
                            1.,
                            self.keyboard_state
                                .visible
                                .then_some(self.keyboard_state.caret),
                        );
                        if hit(ui, rr, "test-field").clicked() {
                            Action::Field(Field::Test)
                        } else {
                            Action::None
                        }
                    }
                    Page::Playing => self.playback(ui, &p, r, s),
                };
                if (self.keyboard_state.visible || self.keyboard_state.slide.value > 0.001)
                    && matches!(self.page, Page::Login | Page::Filter | Page::KeyboardTest)
                {
                    let focus = ui.ctx().data_mut(|d| {
                        let key = GestureFocus::id();
                        let f = d.get_temp_mut_or_default::<GestureFocus>(key);
                        let saved = (!self.keyboard_state.visible).then(|| f.clone());
                        f.enabled = self.keyboard_state.visible;
                        saved
                    });
                    let k = self.keyboard(ui, &p, r, s);
                    if let Some(focus) = focus {
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(GestureFocus::id(), focus));
                    }
                    if !matches!(k, Action::None) {
                        a = k;
                    }
                }
                if !self.status.is_empty() && self.clock - self.status_at < 7. {
                    let yy = if self.keyboard_state.visible {
                        r.bottom() - 300. * s
                    } else {
                        r.bottom() - 26. * s
                    };
                    let rr = Rect::from_center_size(
                        pos2(r.center().x, yy),
                        vec2(r.width() * 0.75, 35. * s),
                    );
                    p.rect_filled(rr, 6., black(0.9));
                    centered(&p, rr, &self.status, 15. * s, white(0.95));
                }
                self.capture_scene(ctx, layer, scene_start);
                if progress < 0.999 {
                    if self.page_forward {
                        ctx.transform_layer_shapes(layer, scene_scale(viewport, scale));
                        self.paint_live_background(
                            &p,
                            viewport,
                            self.scenes.outgoing_page,
                            1. + 0.16 * progress,
                            1. - progress,
                        );
                        paint_scene(
                            &p,
                            viewport,
                            &self.scenes.outgoing.shapes,
                            1. + 0.16 * progress,
                            1. - progress,
                        );
                    } else {
                        // Reverse the entry composition: parent on top, child underneath.
                        ctx.transform_layer_shapes(
                            layer,
                            scene_scale(viewport, 1. + 0.16 * (1. - progress)),
                        );
                        // Draw the child opaque, then the parent with the original entry opacity.
                        self.paint_live_background(
                            &p,
                            viewport,
                            self.scenes.outgoing_page,
                            1. - 0.16 * progress,
                            1.,
                        );
                        paint_scene(
                            &p,
                            viewport,
                            &self.scenes.outgoing.shapes,
                            1. - 0.16 * progress,
                            1.,
                        );
                        self.paint_live_background(
                            &p,
                            viewport,
                            self.page,
                            1. + 0.16 * (1. - progress),
                            progress,
                        );
                        paint_scene(
                            &p,
                            viewport,
                            &self.scenes.last.shapes,
                            1. + 0.16 * (1. - progress),
                            progress,
                        );
                    }
                } else {
                    self.scenes.outgoing.clear();
                    if preview > 0.001
                        && !self.keyboard_state.visible
                        && !matches!(
                            self.page,
                            Page::Detail
                                | Page::Filter
                                | Page::Settings
                                | Page::ContinueWatching
                                | Page::Menu
                                | Page::Overview
                        )
                    {
                        let parent = if self.page == Page::Grid && !self.back_visual_swipe {
                            self.scenes
                                .parents
                                .iter()
                                .rev()
                                .find(|(page, _)| *page == Page::Menu)
                        } else {
                            self.scenes.parents.last()
                        };
                        if let Some((page, scene)) = parent {
                            ctx.transform_layer_shapes(
                                layer,
                                scene_scale(viewport, 1. - 0.16 * preview),
                            );
                            self.paint_live_background(
                                &p,
                                viewport,
                                *page,
                                1. + 0.16 * (1. - preview),
                                preview,
                            );
                            paint_scene(
                                &p,
                                viewport,
                                &scene.shapes,
                                1. + 0.16 * (1. - preview),
                                preview,
                            );
                        }
                    }
                }
                if self.page == Page::Menu
                    && self.menu_index < self.libraries.len()
                    && self.forward_preview.value > 0.001
                {
                    let t = self.forward_preview.value.clamp(0., 1.);
                    let key = self.libraries[self.menu_index].id.clone();
                    let layer = LayerId::new(Order::Foreground, Id::new("forward-grid-preview"));
                    let painter = ctx.layer_painter(layer).with_clip_rect(viewport);
                    painter.rect_filled(viewport, 0., Color32::BLACK);
                    let scale = 0.84 + 0.16 * t;
                    let grid = scene_scale(viewport, scale) * viewport;
                    self.preview_grid(&painter.with_clip_rect(grid), grid, s * scale, &key);
                    self.paint_live_background(
                        &painter,
                        viewport,
                        Page::Menu,
                        1. + 0.16 * t,
                        1. - t,
                    );
                    paint_scene(
                        &painter,
                        viewport,
                        &self.scenes.last.shapes,
                        1. + 0.16 * t,
                        1. - t,
                    );
                }
                if self.settings_forward_swipe.is_none()
                    && self.settings_back_swipe.is_none()
                    && preview <= 0.001
                    && !self.back_tracking
                    && !self.forward_drag
                    && self.forward_preview.value <= 0.001
                {
                    self.action(ctx, a);
                }
                if drawn_scope.0 != self.page {
                    self.start_page_transition(drawn_scope.0);
                }
                ctx.data_mut(|d| {
                    let key = GestureFocus::id();
                    let f = d.get_temp_mut_or_default::<GestureFocus>(key);
                    if !f.targets.iter().any(|(id, _)| Some(*id) == f.selected) {
                        f.selected = f.targets.first().map(|(id, _)| *id);
                    }
                    f.activate = false;
                });
                if drawn_scope != (self.page, self.keyboard_state.visible) {
                    ctx.data_mut(|d| d.remove::<GestureFocus>(GestureFocus::id()));
                    self.focus_pan = Vec2::ZERO;
                }
            });
        let spring_running = [
            self.x,
            self.y,
            self.zoom,
            self.detail_zoom,
            self.detail,
            self.overview,
            self.overview_menu_slide,
            self.sheet,
            self.trailer,
            self.controls,
            self.page_scale,
            self.back_preview,
            self.forward_preview,
            self.keyboard_state.slide,
            self.quit_slide,
            self.quit_scroll,
            self.menu_scroll,
            self.resume.scroll,
            self.settings_scroll,
            self.menu_submenu_slide,
            self.menu_submenu_y,
            self.language_scroll,
            self.language_parent_scroll,
            self.language_slide,
            self.language_child_slide,
        ]
        .into_iter()
        .any(Spring::is_moving);
        #[cfg(not(target_arch = "wasm32"))]
        let spring_running = spring_running || self.controller_qr_slide.is_moving();
        if spring_running
            || self.gesture.needs_tick()
            || drawn_scope != (self.page, self.keyboard_state.visible)
            || has_constellation(self.page)
            || self.clock - self.filter_started < 0.35
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        let status_remaining = 7. - (self.clock - self.status_at);
        if !self.status.is_empty() && status_remaining > 0. {
            ctx.request_repaint_after_secs(status_remaining);
        }
        if self.page == Page::Playing && self.player.as_ref().is_some_and(|p| p.loaded) {
            ctx.request_repaint_after_secs((10.001 - (self.clock - self.report_at)).max(0.));
        }
        if self.page == Page::Playing && self.scrub.active && !self.scrub.pending {
            let remaining = 0.12 - (self.clock - self.scrub.changed);
            if remaining > 0. {
                ctx.request_repaint_after_secs(remaining);
            }
        }
    }
}

#[derive(Clone, Default)]
struct SceneSnapshot {
    shapes: Vec<epaint::ClippedShape>,
    textures: Vec<TextureHandle>,
}

impl SceneSnapshot {
    fn clear(&mut self) {
        self.shapes.clear();
        self.textures.clear();
    }
}

pub(super) struct TransitionScenes {
    parents: Vec<(Page, SceneSnapshot)>,
    last: SceneSnapshot,
    outgoing: SceneSnapshot,
    outgoing_page: Page,
}

impl Default for TransitionScenes {
    fn default() -> Self {
        Self {
            parents: Vec::new(),
            last: SceneSnapshot::default(),
            outgoing: SceneSnapshot::default(),
            outgoing_page: Page::Login,
        }
    }
}

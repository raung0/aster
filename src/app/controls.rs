use super::*;

impl App {
    fn commit_gesture_back(&mut self, ctx: &Context, swipe: bool) {
        if self.page == Page::Menu && !self.keyboard {
            self.quit_slide.value = self.back_preview.value;
            self.quit_slide.velocity = self.back_preview.velocity;
            self.back_tracking = false;
            self.back_preview.set(0.);
            self.back(ctx);
            return;
        }
        self.back_commit = Some((swipe, self.back_preview.value));
        self.back_release_velocity = self.back_preview.velocity.clamp(0., 5.);
        self.back_tracking = false;
        self.back_preview.set(0.);
        if self.keyboard {
            self.keyboard = false;
        } else if !swipe && self.page == Page::Grid {
            self.stack.clear();
            self.back(ctx);
            self.zoom.set(1.);
        } else {
            self.back(ctx);
        }
    }
    pub(super) fn controls_input(&mut self, ctx: &Context, dt: f32) {
        let g = self.gesture.read(ctx, dt);
        // A local back consumes the entire physical gesture, including release.
        if self.local_back_latched {
            if !g.swipe_active && !g.active {
                self.local_back_latched = false;
                self.pinch_latched = false;
            }
            return;
        }
        // Keyboard back is local: never start a parent-page preview.
        if self.keyboard
            && (g.back
                || g.menu
                || (g.swipe_active && g.swipe_delta > 0.)
                || (g.active && g.zoom < 0.999))
        {
            self.back_tracking = false;
            self.back_swipe = false;
            self.back_preview.set(0.);
            self.back_commit = None;
            self.local_back_latched = g.swipe_active || g.active;
            self.keyboard = false;
            self.reset_keyboard();
            return;
        }
        // g.active also covers ordinary one-finger mouse motion. Only
        // suppress actual swipe/pinch input, not keyboard pointer movement.
        if self.keyboard && (g.swipe_active || g.swipe_released || (g.zoom - 1.).abs() > 0.001) {
            return;
        }
        if self.page == Page::Menu && self.quit_open {
            if self.quit_swipe.is_some() || (g.swipe_active && g.swipe_delta < 0.) {
                let progress = self.quit_swipe.unwrap_or(0.);
                if g.swipe_released || !g.swipe_active || g.back || !ctx.input(|i| i.focused) {
                    self.quit_swipe = None;
                    if g.swipe_released
                        && !g.swipe_cancelled
                        && !g.back
                        && motion::back_should_commit(progress, -g.swipe_velocity)
                    {
                        self.quit_open = false;
                    }
                } else {
                    self.quit_swipe = Some((progress - g.swipe_delta).clamp(0., 1.));
                }
                return;
            }
            if g.back
                || g.menu
                || (g.active && g.zoom < 0.999)
                || (g.swipe_active && g.swipe_delta > 0.)
            {
                self.quit_open = false;
                self.local_back_latched = g.active || g.swipe_active;
                return;
            }
            let (up, down, enter) = ctx.input(|i| {
                (
                    i.key_pressed(Key::ArrowUp),
                    i.key_pressed(Key::ArrowDown),
                    i.key_pressed(Key::Enter) || i.pointer.button_pressed(PointerButton::Primary),
                )
            });
            self.scroll_acc += g.pan.y;
            if up || self.scroll_acc < -35. {
                self.quit_index = 0;
                self.scroll_acc = 0.;
            }
            if down || self.scroll_acc > 35. {
                self.quit_index = 1;
                self.scroll_acc = 0.;
            }
            if enter {
                if self.quit_index == 0 {
                    self.action(ctx, Action::Quit);
                } else {
                    self.quit_open = false;
                }
            }
            return;
        }
        // Forward swipes open only the currently focused settings child.
        let settings_can_open = self.page == Page::Settings
            && !self.language_add
            && !self.language_remove
            && (self.language_menu.is_some()
                || matches!(self.settings_scroll.target as usize, 3 | 4));
        if self.settings_forward_swipe.is_some()
            || (settings_can_open
                && !self.back_tracking
                && g.swipe_active
                && g.swipe_delta < 0.
                && (g.zoom - 1.).abs() <= 0.001)
        {
            let progress = self.settings_forward_swipe.unwrap_or(0.);
            if g.swipe_released || !g.swipe_active || g.back || !ctx.input(|i| i.focused) {
                self.settings_forward_swipe = None;
                if settings_can_open
                    && g.swipe_released
                    && !g.swipe_cancelled
                    && !g.back
                    && ctx.input(|i| i.focused)
                    && motion::back_should_commit(progress, -g.swipe_velocity)
                {
                    if let Some(sub) = self.language_menu {
                        self.open_language_child(sub);
                        self.language_child_slide.value = progress;
                        self.language_child_y.value = 1. - progress;
                    } else {
                        self.action(
                            ctx,
                            Action::LanguageMenu(self.settings_scroll.target as usize == 4),
                        );
                        self.language_slide.value = progress;
                        self.language_y.value = 1. - progress;
                    }
                }
            } else {
                self.settings_forward_swipe = Some((progress - g.swipe_delta).clamp(0., 1.));
            }
            return;
        }
        if self.page == Page::Settings && self.language_menu.is_some() {
            if self.settings_back_swipe.is_some() || (g.swipe_active && g.swipe_delta > 0.) {
                let progress = self.settings_back_swipe.unwrap_or(0.);
                if g.swipe_released || !g.swipe_active || g.back || !ctx.input(|i| i.focused) {
                    self.settings_back_swipe = None;
                    if g.swipe_released
                        && !g.swipe_cancelled
                        && !g.back
                        && ctx.input(|i| i.focused)
                        && motion::back_should_commit(progress, g.swipe_velocity)
                    {
                        self.close_language_menu();
                    }
                } else {
                    self.settings_back_swipe = Some((progress + g.swipe_delta).clamp(0., 1.));
                }
                return;
            }
            if g.back || g.menu || (g.active && g.zoom < 0.999) {
                self.close_language_menu();
                self.local_back_latched = g.swipe_active || g.active;
                return;
            }
            self.language_input(ctx, g.pan.y);
            return;
        }
        // Player overlays consume back locally, never through page transitions.
        let player_overlay = self.page == Page::Playing
            && (self.track_popup.is_some() || self.volume_active || self.scrub_active);
        if player_overlay
            && (g.back
                || g.menu
                || (g.swipe_active && g.swipe_delta > 0.)
                || (g.active && g.zoom < 0.999))
        {
            self.back_tracking = false;
            self.back_swipe = false;
            self.back_preview.set(0.);
            self.back_commit = None;
            // Consume the remainder of this gesture even after the overlay closes.
            self.local_back_latched = g.swipe_active || g.active;
            self.back(ctx);
            return;
        }
        let can_forward =
            !self.keyboard && matches!(self.page, Page::Menu | Page::Grid | Page::Detail);
        if self.forward_drag
            || (can_forward
                && !self.back_tracking
                && !self.sheet_drag
                && g.swipe_active
                && g.swipe_delta < 0.
                && (g.zoom - 1.).abs() <= 0.001)
        {
            if !self.forward_drag {
                self.forward_drag = true;
                if self.page == Page::Grid {
                    let i = motion::index(
                        self.x.target.round() as i32,
                        self.y.target.round() as i32,
                        self.visible.len(),
                    );
                    self.selected = self.visible.get(i).map(|&j| self.items[j].clone());
                }
            }
            if g.swipe_released || !g.swipe_active || g.back || !ctx.input(|i| i.focused) {
                let commit = g.swipe_released
                    && !g.swipe_cancelled
                    && !g.back
                    && motion::back_should_commit(self.forward_preview.value, -g.swipe_velocity);
                self.forward_drag = false;
                self.forward_preview.target = 0.;
                if commit {
                    let progress = self.forward_preview.value;
                    self.forward_preview.set(0.);
                    if self.page == Page::Menu {
                        self.back_commit = Some((true, progress));
                        self.back_release_velocity = (-g.swipe_velocity).clamp(0., 5.);
                        self.action(ctx, Action::Menu(self.menu_index));
                    } else if self.page == Page::Grid {
                        let i = motion::index(
                            self.x.target.round() as i32,
                            self.y.target.round() as i32,
                            self.visible.len(),
                        );
                        self.open(ctx, i);
                        self.detail.value = progress;
                    } else if self.page == Page::Detail {
                        self.detail_action(ctx, 3);
                        self.overview.set(progress);
                        self.overview.target = 1.;
                        self.overview.velocity = (-g.swipe_velocity).clamp(0., 5.);
                    }
                }
            } else {
                self.forward_preview.value =
                    (self.forward_preview.value - g.swipe_delta).clamp(0., 1.);
                self.forward_preview.target = self.forward_preview.value;
            }
            return;
        }
        let can_back = !player_overlay && (self.keyboard || self.page != Page::Login);
        // Escape/focus loss must always unwind a partially painted back transition.
        if self.back_tracking && (g.back || !ctx.input(|i| i.focused) || !can_back) {
            self.back_tracking = false;
            self.back_swipe = false;
            self.pinch_latched = false;
            self.grid_pinch_zoom = false;
            self.back_preview.target = 0.;
            self.back_preview.velocity = 0.;
            return;
        }
        if self.back_swipe && (g.swipe_released || !g.swipe_active) {
            self.back_preview.velocity = g.swipe_velocity.clamp(-5., 5.);
            self.back_tracking = false;
            if g.swipe_released
                && !g.swipe_cancelled
                && motion::back_should_commit(self.back_preview.value, self.back_preview.velocity)
                && can_back
            {
                self.commit_gesture_back(ctx, true);
            }
            self.back_preview.target = 0.;
            self.back_swipe = false;
            return;
        }
        if g.swipe_active
            && !g.swipe_released
            && g.swipe_delta > 0.
            && (g.zoom - 1.).abs() <= 0.001
            && !self.pinch_latched
            && can_back
            && !self.back_swipe
            && !self.back_tracking
        {
            self.back_swipe = true;
            self.back_tracking = true;
            self.back_visual_swipe = true;
        }
        if self.back_swipe {
            self.back_preview.value = (self.back_preview.value + g.swipe_delta).clamp(0., 1.);
            self.back_preview.target = self.back_preview.value;
            self.back_preview.velocity = g.swipe_velocity.clamp(-5., 5.);
            return;
        }
        if g.released || (self.back_tracking && !g.active) {
            if self.grid_pinch_zoom
                && self.page == Page::Grid
                && self.pending_open.is_none()
                && self.zoom.target > 1.
            {
                self.zoom.target = 1.;
            }
            self.grid_pinch_zoom = false;
            if g.released
                && !g.pinch_cancelled
                && self.back_tracking
                && !self.pinch_latched
                && can_back
                && motion::back_should_commit(self.back_preview.value, self.back_preview.velocity)
            {
                self.commit_gesture_back(ctx, false);
            }
            self.back_tracking = false;
            self.pinch_latched = false;
            self.back_preview.target = 0.;
        }
        if g.active && !g.released && (g.zoom - 1.).abs() > 0.001 {
            if self.pinch_latched {
                return;
            }
            if can_back
                && (self.back_tracking
                    || (!self.grid_pinch_zoom
                        && g.zoom < 1.
                        && (self.page != Page::Grid
                            || self.zoom.target <= 0.321 && self.zoom.value <= 0.325)))
            {
                self.back_tracking = true;
                let delta = -g.zoom.ln() / 0.24;
                self.back_preview.value = (self.back_preview.value + delta).clamp(0., 1.);
                self.back_preview.target = self.back_preview.value;
                let weight = 1. - (-dt.max(0.001) / 0.035).exp();
                self.back_preview.velocity = (self.back_preview.velocity
                    + (delta / dt.max(0.008) - self.back_preview.velocity) * weight)
                    .clamp(-5., 5.);
                self.back_visual_swipe = false;
                return;
            }
            if self.page == Page::Grid && g.zoom < 1. && self.zoom.target * g.zoom <= 0.32 {
                self.zoom.target = 0.32;
                self.pinch_latched = true;
                return;
            }
        }
        if g.back || (g.menu && !matches!(self.page, Page::Grid | Page::Filter | Page::Playing)) {
            if self.keyboard {
                self.keyboard = false;
                return;
            }
            self.back(ctx);
            return;
        }
        // Filter gestures use the opposite sign from the raw wheel delta.
        if matches!(self.page, Page::Grid | Page::Filter) && !self.keyboard {
            if g.sheet_active && (self.sheet_drag || g.sheet_delta != 0.) {
                if !self.sheet_drag {
                    if self.page == Page::Grid && g.sheet_delta <= 0. {
                        return;
                    }
                    self.sheet_started_closed = self.page == Page::Grid;
                    if self.page == Page::Grid {
                        self.action(ctx, Action::Filter);
                    }
                    self.sheet_drag = true;
                    self.sheet_velocity = self.sheet.velocity.clamp(-5., 5.);
                }
                if g.sheet_delta != 0. {
                    let delta = g.sheet_delta / (ctx.screen_rect().height() * 0.45).max(1.);
                    self.sheet.value = (self.sheet.value + delta).clamp(0., 1.);
                    let weight = 1. - (-dt.max(0.001) / 0.035).exp();
                    self.sheet_velocity = (self.sheet_velocity
                        + (delta / dt.max(0.008) - self.sheet_velocity) * weight)
                        .clamp(-5., 5.);
                }
                self.sheet.target = self.sheet.value;
                return;
            }
            if self.sheet_drag && g.sheet_released {
                self.sheet_drag = false;
                let close = if g.swipe_cancelled {
                    self.sheet_started_closed
                } else {
                    motion::back_should_commit(1. - self.sheet.value, -self.sheet_velocity)
                };
                if close {
                    self.back(ctx);
                }
                self.sheet.target = if close { 0. } else { 1. };
                self.sheet.velocity = self.sheet_velocity;
                return;
            }
        }
        if g.menu && matches!(self.page, Page::Grid | Page::Filter) {
            self.action(ctx, Action::Filter);
            return;
        }
        let (up, down, left, right, enter, space, mouse) = ctx.input(|i| {
            (
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::Enter) || i.pointer.button_pressed(PointerButton::Primary),
                i.key_pressed(Key::Space),
                i.pointer.any_pressed(),
            )
        });
        let generic = matches!(
            self.page,
            Page::Login
                | Page::Filter
                | Page::Overview
                | Page::Settings
                | Page::Developer
                | Page::KeyboardTest
        );
        if g.released {
            self.focus_pan = Vec2::ZERO;
            self.scroll_acc = 0.;
            self.playback_pan = Vec2::ZERO;
            self.playback_axis = None;
        }
        #[cfg(target_arch = "wasm32")]
        let (direct_pointer, keyboard_enter) = (
            !self.pointer_lock.as_ref().is_some_and(|lock| lock.locked()),
            ctx.input(|i| i.key_pressed(Key::Enter)),
        );
        let mut edge_scroll = 0;
        let key = GestureFocus::id();
        ctx.data_mut(|d| {
            let mut f = d.get_temp::<GestureFocus>(key).unwrap_or_default();
            f.enabled = generic;
            f.activate = generic && enter;
            #[cfg(target_arch = "wasm32")]
            {
                f.direct_pointer = direct_pointer;
                if direct_pointer {
                    f.activate = generic && keyboard_enter;
                }
            }
            if generic && self.keyboard {
                // A hidden pointer integrates both axes without throwing away
                // sub-key motion. Keep it across finger lifts and wide keys.
                if let Some(bounds) = f.targets.iter().map(|(_, r)| *r).reduce(|a, b| a.union(b)) {
                    let origin = f
                        .targets
                        .iter()
                        .find(|(id, _)| Some(*id) == f.selected)
                        .map(|(_, r)| r.center())
                        .unwrap_or(bounds.center());
                    let mut point = f
                        .keyboard_point
                        .filter(|p| bounds.contains(*p))
                        .unwrap_or(origin);
                    point += g.pan;
                    point = pos2(
                        point.x.clamp(bounds.left(), bounds.right()),
                        point.y.clamp(bounds.top(), bounds.bottom()),
                    );
                    if left || right || up || down {
                        let dir = vec2(
                            (right as i32 - left as i32) as f32,
                            (down as i32 - up as i32) as f32,
                        );
                        if let Some((_, rect)) = f
                            .targets
                            .iter()
                            .filter_map(|(id, rect)| {
                                let offset = rect.center() - origin;
                                let forward = offset.dot(dir);
                                let side = (offset - dir * forward).length();
                                if forward <= 1. || (dir.x != 0. && dir.y == 0. && side > 1.) {
                                    return None;
                                }
                                Some(((id, rect), forward * 1000. + side))
                            })
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                            .map(|(target, _)| target)
                        {
                            point = rect.center();
                        }
                    }
                    f.keyboard_point = Some(point);
                    // Distance to the actual key rectangle, not its center:
                    // a wide spacebar or modifier owns its full surface.
                    f.selected = f
                        .targets
                        .iter()
                        .min_by(|a, b| {
                            let distance = |r: Rect| {
                                let nearest = pos2(
                                    point.x.clamp(r.left(), r.right()),
                                    point.y.clamp(r.top(), r.bottom()),
                                );
                                (point - nearest).length_sq()
                            };
                            distance(a.1).total_cmp(&distance(b.1))
                        })
                        .map(|(id, _)| *id);
                }
            } else if generic {
                f.keyboard_point = None;
                let mut delta = g.pan;
                if left {
                    delta.x -= 50.;
                }
                if right {
                    delta.x += 50.;
                }
                if up {
                    delta.y -= 50.;
                }
                if down {
                    delta.y += 50.;
                }
                if delta.length() > 0. {
                    self.focus_pan += delta;
                }
                if self.focus_pan.length() >= 30. {
                    let v = self.focus_pan;
                    self.focus_pan = Vec2::ZERO;
                    let dir = if v.x.abs() > v.y.abs() {
                        vec2(v.x.signum(), 0.)
                    } else {
                        vec2(0., v.y.signum())
                    };
                    if let Some((_, origin)) =
                        f.targets.iter().find(|(id, _)| Some(*id) == f.selected)
                    {
                        let origin = origin.center();
                        let previous = f.selected;
                        f.selected = f
                            .targets
                            .iter()
                            .filter_map(|(id, rect)| {
                                let offset = rect.center() - origin;
                                let forward = offset.dot(dir);
                                if forward <= 1. {
                                    return None;
                                }
                                let side = (offset - dir * forward).length();
                                if self.keyboard {
                                    // Horizontal moves stay in the current row; vertical moves
                                    // choose the adjacent row before comparing horizontal distance.
                                    if dir.x != 0. && side > 1. {
                                        return None;
                                    }
                                    let score = if dir.y != 0. {
                                        forward * 1000. + side
                                    } else {
                                        forward
                                    };
                                    Some((*id, score))
                                } else {
                                    Some((*id, forward + side * 4.))
                                }
                            })
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                            .map(|(id, _)| id)
                            .or(f.selected);
                        if previous == f.selected && !self.keyboard {
                            edge_scroll = dir.y as i32;
                        }
                    }
                }
            }
            f.targets.clear();
            d.insert_temp(key, f);
        });
        if self.page == Page::Playing && g.menu {
            self.back(ctx);
            return;
        }
        if self.page != Page::Grid
            || (g.zoom - 1.).abs() > 0.001
            || g.swipe_active
            || g.sheet_active
        {
            self.grid_touch_pan = false;
        }
        match self.page {
            Page::Grid => {
                if (g.zoom - 1.).abs() > 0.001 {
                    self.pending_open = None;
                    self.grid_pinch_zoom = true;
                    self.action(ctx, Action::Zoom(g.zoom));
                }
                if g.pan.length_sq() > 0.01 {
                    self.pending_open = None;
                    let scale = ctx.screen_rect().height() / 810.;
                    let pan = if self.invert_grid_pan { -g.pan } else { g.pan };
                    let delta = vec2(
                        pan.x / (142. * self.zoom.value * scale).max(10.),
                        pan.y / (210. * self.zoom.value * scale).max(10.),
                    );
                    self.x.target += delta.x;
                    self.y.target += delta.y;
                    self.grid_touch_pan = true;
                }
                if g.finger_released && std::mem::take(&mut self.grid_touch_pan) {
                    self.x.target = self.x.target.round();
                    self.y.target = self.y.target.round();
                }
                if left {
                    self.x.target = self.x.target.round() - 1.;
                }
                if right {
                    self.x.target = self.x.target.round() + 1.;
                }
                if up {
                    self.y.target = self.y.target.round() - 1.;
                }
                if down {
                    self.y.target = self.y.target.round() + 1.;
                }
                if enter && !self.visible.is_empty() {
                    let i = motion::index(
                        self.x.target.round() as i32,
                        self.y.target.round() as i32,
                        self.visible.len(),
                    );
                    if self.zoom.target < 0.99 {
                        self.pending_open = None;
                        self.focus(i, false);
                        self.zoom.target = 1.;
                    } else {
                        self.focus(i, true);
                    }
                }
                if enter && self.visible.is_empty() {
                    self.action(ctx, Action::Filter);
                }
            }
            Page::Menu | Page::Detail => {
                self.scroll_acc += g.pan.y;
                let step = if self.scroll_acc > 35. || down {
                    self.scroll_acc = 0.;
                    1
                } else if self.scroll_acc < -35. || up {
                    self.scroll_acc = 0.;
                    -1
                } else {
                    0
                };
                if self.page == Page::Menu {
                    self.menu_index = (self.menu_index as i32 + step)
                        .clamp(0, self.libraries.len() as i32)
                        as usize;
                    if enter {
                        self.action(ctx, Action::Menu(self.menu_index));
                    }
                } else {
                    self.detail_index = (self.detail_index as i32 + step).clamp(0, 4) as usize;
                    if enter {
                        self.detail_action(ctx, self.detail_index);
                    }
                }
            }
            Page::Filter | Page::Overview => {
                if !self.keyboard
                    && (self.page == Page::Filter || self.browsing)
                    && edge_scroll != 0
                {
                    self.list_offset = (self.list_offset as i32 + edge_scroll).max(0) as usize;
                }
            }
            Page::Playing => {
                if mouse || g.active || space || up || down || left || right || enter {
                    self.last_touch = self.clock;
                }
                let loaded = self.player.as_ref().is_some_and(|p| p.loaded);
                if loaded {
                    if let Some((subtitles, selected, rows)) = &mut self.track_popup {
                        if enter {
                            let subtitles = *subtitles;
                            let id = rows[*selected].0.clone();
                            let language = self.player.as_ref().and_then(|p| {
                                p.cmd(&["set", if subtitles { "sid" } else { "aid" }, &id])
                                    .ok()?;
                                p.track_language(subtitles, &id)
                            });
                            self.track_popup = None;
                            if let Some(language) = language {
                                if let Err(e) = self.remember_track(subtitles, language) {
                                    self.notify(e);
                                }
                            }
                            self.playback_pan = Vec2::ZERO;
                        } else {
                            self.playback_pan +=
                                g.pan + vec2(0., 50. * (down as i32 - up as i32) as f32);
                            if self.playback_pan.y.abs() >= 30. {
                                *selected = (*selected as i32 + self.playback_pan.y.signum() as i32)
                                    .clamp(0, rows.len() as i32 - 1)
                                    as usize;
                                self.playback_pan = Vec2::ZERO;
                            }
                        }
                        return;
                    }
                    if enter {
                        self.playback_pan = Vec2::ZERO;
                        match self.player_focus {
                            0 => self.action(ctx, Action::Relative(-10.)),
                            1 => self.adjacent_episode(ctx, -1),
                            2 => self.action(ctx, Action::Toggle),
                            3 => self.adjacent_episode(ctx, 1),
                            4 => self.action(ctx, Action::Relative(10.)),
                            5 => self.volume_active = !self.volume_active,
                            6 => {
                                if let (Some(api), Some(item)) =
                                    (self.session.clone(), self.playback_item.clone())
                                {
                                    let mut changed = item.clone();
                                    changed.user_data.is_favorite = !changed.user_data.is_favorite;
                                    self.update_item(changed.clone());
                                    self.playback_item = Some(changed);
                                    self.job(ctx, async move {
                                        Reply::Notice(api.favorite(&item).await)
                                    });
                                }
                            }
                            7 => self.action(ctx, Action::Subtitle),
                            8 => self.action(ctx, Action::Audio),
                            9 if self
                                .player
                                .as_ref()
                                .is_some_and(|p| p.duration.is_finite() && p.duration > 0.) =>
                            {
                                if self.scrub_active {
                                    self.finish_scrub(true);
                                } else if let Some(p) = &mut self.player {
                                    let resume = !p.paused;
                                    if p.cmd(&["set", "pause", "yes"]).is_ok() {
                                        p.paused = true;
                                        self.scrub_resume = resume;
                                        self.scrub_active = true;
                                        self.scrub_target = p.position.clamp(0., p.duration);
                                        self.scrub_generation =
                                            self.scrub_generation.wrapping_add(1);
                                        self.scrub_requested = None;
                                        self.scrub_preview = None;
                                        self.scrub_changed = self.clock;
                                    }
                                }
                            }
                            _ => {}
                        }
                    } else if self.scrub_active {
                        let dx = g.pan.x as f64;
                        let speed = dx.abs() / (dt as f64).max(0.008);
                        let gain = (speed / 250.).clamp(1., 12.);
                        let delta = dx * 0.12 * gain + 10. * (right as i32 - left as i32) as f64;
                        if delta != 0. {
                            if let Some(p) = &self.player {
                                self.scrub_target =
                                    (self.scrub_target + delta).clamp(0., p.duration.max(0.));
                                self.scrub_changed = self.clock;
                            }
                        }
                    } else {
                        self.playback_pan += g.pan
                            + vec2(
                                50. * (right as i32 - left as i32) as f32,
                                50. * (down as i32 - up as i32) as f32,
                            );
                        if self.playback_pan.length() >= 30. {
                            let d = self.playback_pan;
                            self.playback_pan = Vec2::ZERO;
                            if self.volume_active {
                                if d.x.abs() >= d.y.abs() {
                                    if let Some(p) = &mut self.player {
                                        p.set_volume(p.volume + 5. * d.x.signum() as f64);
                                    }
                                }
                            } else if d.y.abs() > d.x.abs() {
                                if d.y < 0. {
                                    self.player_focus = 9;
                                } else if self.player_focus == 9 {
                                    self.player_focus = 2;
                                }
                            } else if self.player_focus != 9 {
                                let step = d.x.signum() as i32;
                                let mut candidate = self.player_focus as i32 + step;
                                while (0..=8).contains(&candidate) {
                                    if self.player_button_enabled(candidate as usize) {
                                        self.player_focus = candidate as usize;
                                        break;
                                    }
                                    candidate += step;
                                }
                            }
                        }
                    }
                    if space && !self.scrub_active {
                        self.action(ctx, Action::Toggle);
                    }
                }
            }
            _ => {}
        }
        if self.keyboard {
            let events = ctx.input(|i| i.events.clone());
            for e in events {
                match e {
                    Event::Text(s) => self.keyboard_text(&s),
                    Event::Key {
                        key: Key::Backspace,
                        pressed: true,
                        ..
                    } => self.keyboard_text("⌫"),
                    _ => {}
                }
            }
        }
    }
}

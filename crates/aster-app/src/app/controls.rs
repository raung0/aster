//! Gesture interpretation and page-level control dispatch.

use super::*;
use crate::input::{Direction, SwipeDirection, VerticalDirection};

impl App {
    fn commit_gesture_back(&mut self, ctx: &Context, swipe: bool) {
        let from = self.page;
        let progress = self.back_preview.value;
        if from == Page::Menu && !self.keyboard_state.visible {
            self.quit_slide.value = progress;
            self.quit_slide.velocity = 0.;
        }
        let exit_grid = !self.keyboard_state.visible && !swipe && from == Page::Grid;
        if exit_grid {
            self.library_history.clear();
        }
        self.back(ctx);
        if exit_grid {
            self.zoom.set(1.);
        }
        if self.page != from {
            self.back_commit = Some((swipe, progress));
        }
    }

    fn dismiss_with_gesture(&mut self, ctx: &Context, g: &input::Gestures) {
        self.local_back_latched = g.swipe_active || g.active;
        self.back(ctx);
    }

    /// Resolve gestures in UI priority order, then dispatch ordinary navigation.
    pub(super) fn controls_input(&mut self, ctx: &Context, dt: f32) {
        let mut g = self.gesture.read(ctx, dt);
        let list = !self.keyboard_state.visible
            && matches!(
                self.page,
                Page::Menu
                    | Page::ContinueWatching
                    | Page::Detail
                    | Page::Overview
                    | Page::Settings
                    | Page::Filter
            )
            && !g.swipe_active
            && !g.sheet_active
            && (g.zoom - 1.).abs() < 0.001;
        g.pan.y += self.gesture.list_hold(g.pan, list, dt);
        let nav = g.navigation;
        if self.page == Page::Playing {
            g.back = nav.back_once;
        }

        // Row actions and modal back handling take priority over page navigation.
        let context_menu = ctx.input(|i| {
            i.key_pressed(crate::input::TWO_FINGER_TAP_KEY)
                || i.pointer.button_pressed(PointerButton::Secondary)
        });
        let can_open_row_menu = self.page == Page::Overview
            && self.browsing
            && self.overview_row_menu.is_none()
            && self.overview_menu_outgoing.is_none();
        if can_open_row_menu && (g.menu || context_menu) {
            #[cfg(target_arch = "wasm32")]
            let secondary_position = ctx.input(|i| {
                i.pointer
                    .button_pressed(PointerButton::Secondary)
                    .then(|| i.pointer.interact_pos())
                    .flatten()
            });
            let focused = ctx.data(|d| {
                let focus = d.get_temp::<GestureFocus>(GestureFocus::id())?;
                #[cfg(target_arch = "wasm32")]
                if focus.direct_pointer {
                    if let Some(position) = secondary_position {
                        return focus
                            .targets
                            .iter()
                            .find(|(_, rect)| rect.contains(position))
                            .map(|(id, _)| *id);
                    }
                }
                focus.selected
            });
            if let Some(target) = self
                .overview_row_targets
                .iter()
                .find(|(row, _, _)| Some(*row) == focused)
            {
                self.overview_row_menu = Some(target.clone());
                self.overview_row_press = None;
                self.focus_pan = Vec2::ZERO;
                ctx.request_repaint();
                return;
            }
        }
        if context_menu {
            if self.page == Page::Overview && self.overview_row_menu.is_some() {
                self.dismiss_with_gesture(ctx, &g);
            }
            return;
        }
        // A local back consumes the entire physical gesture, including release.
        if self.local_back_latched {
            if !g.swipe_active && !g.active {
                self.local_back_latched = false;
                self.pinch_latched = false;
            }
            return;
        }
        // Keyboard back is local: never start a parent-page preview.
        if self.keyboard_state.visible && g.local_back() {
            self.dismiss_with_gesture(ctx, &g);
            return;
        }
        // g.active also covers ordinary one-finger mouse motion. Only
        // suppress actual swipe/pinch input, not keyboard pointer movement.
        if self.keyboard_state.visible
            && (g.swipe_active || g.swipe_released || (g.zoom - 1.).abs() > 0.001)
        {
            return;
        }
        if self.page == Page::Menu && self.quit_open {
            if g.back || g.menu {
                self.quit_swipe = None;
                self.dismiss_with_gesture(ctx, &g);
                return;
            }
            if self.quit_swipe.is_some() || g.swipe_started(SwipeDirection::Left) {
                let progress = self
                    .quit_swipe
                    .unwrap_or(1. - self.quit_slide.value.clamp(0., 1.));
                if g.swipe_finished(nav.focused) {
                    self.quit_swipe = None;
                    if g.swipe_committed(progress, SwipeDirection::Left, true) {
                        self.quit_open = false;
                    }
                } else {
                    let progress = g.swipe_progress(progress, SwipeDirection::Left);
                    self.quit_swipe = Some(progress);
                    self.quit_slide.value =
                        motion::follow_slide(self.quit_slide.value, 1. - progress, dt);
                    self.quit_slide.velocity = 0.;
                }
                return;
            }
            if g.local_back() {
                self.dismiss_with_gesture(ctx, &g);
                return;
            }
            let keyboard_step = nav.vertical_step();
            let step = nav.step(&mut self.scroll_acc, g.pan.y - g.sheet_delta, 35.000_004);
            if step != 0 {
                self.quit_index = if keyboard_step != 0 {
                    motion::wrap_selection(self.quit_index, keyboard_step, 2)
                } else {
                    (self.quit_index as i32 + step).clamp(0, 1) as usize
                };
            }
            if nav.activate {
                if self.quit_index == 0 {
                    self.action(ctx, Action::Quit);
                } else {
                    self.quit_open = false;
                }
            }
            return;
        }
        // Controller and settings children resolve input before the main pages.
        #[cfg(not(target_arch = "wasm32"))]
        if self.controller_popup_open() && g.local_back() {
            self.dismiss_with_gesture(ctx, &g);
            return;
        }
        // Forward swipes open only the currently focused settings child.
        let settings_index = self.settings_scroll.target as usize;
        let controller_focused = cfg!(not(target_arch = "wasm32"))
            && self.language_menu.is_none()
            && settings_index == 5;
        let developer_focused = cfg!(debug_assertions)
            && self.language_menu.is_none()
            && settings_index == DEVELOPER_SETTINGS_INDEX;
        let settings_can_open = self.page == Page::Settings
            && !self.controller_open
            && !self.developer_open
            && self.language_child.is_none()
            && (self.language_menu.is_some()
                || matches!(settings_index, 3 | 4)
                || controller_focused
                || developer_focused);
        if self.settings_forward_swipe.is_some()
            || (settings_can_open
                && self.settings_back_swipe.is_none()
                && !self.back_tracking
                && g.swipe_started(SwipeDirection::Left)
                && (g.zoom - 1.).abs() <= 0.001)
        {
            if self.settings_forward_swipe.is_none() {
                self.settings_column_kind = if developer_focused {
                    SettingsColumn::Developer
                } else {
                    SettingsColumn::Language
                };
                #[cfg(not(target_arch = "wasm32"))]
                if controller_focused {
                    self.settings_column_kind = SettingsColumn::Controller;
                    self.load_controller_urls();
                    self.controller_selected = 0;
                    self.language_parent_scroll.set(0.);
                }
            }
            let child = self.language_menu.is_some();
            let current = if child {
                self.language_child_slide.value
            } else {
                self.language_slide.value
            };
            let progress = self.settings_forward_swipe.unwrap_or(current.clamp(0., 1.));
            let focused = nav.focused;
            if g.swipe_finished(focused) {
                self.settings_forward_swipe = None;
                let slide = if child {
                    &mut self.language_child_slide
                } else {
                    &mut self.language_slide
                };
                slide.velocity = 0.;
                if settings_can_open && g.swipe_committed(progress, SwipeDirection::Left, focused) {
                    if let Some(sub) = self.language_menu {
                        self.open_language_child(sub);
                    } else {
                        #[cfg(not(target_arch = "wasm32"))]
                        if controller_focused {
                            self.controller_open = true;
                            self.controller_qr = None;
                            self.controller_qr_slide.set(0.);
                            self.language_delta = 0.;
                        }
                        if developer_focused {
                            self.action(ctx, Action::Developer);
                        } else if !controller_focused {
                            self.action(ctx, Action::LanguageMenu(settings_index == 4));
                        }
                    }
                }
            } else {
                let progress = g.swipe_progress(progress, SwipeDirection::Left);
                self.settings_forward_swipe = Some(progress);
                let slide = if child {
                    &mut self.language_child_slide
                } else {
                    &mut self.language_slide
                };
                slide.value = motion::follow_slide(slide.value, progress, dt);
                slide.velocity = 0.;
            }
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let controller_list = self.controller_open && !self.controller_popup_open();
        #[cfg(target_arch = "wasm32")]
        let controller_list = false;
        if self.page == Page::Settings
            && (self.language_menu.is_some() || controller_list || self.developer_open)
        {
            if self.settings_back_swipe.is_some() || g.swipe_started(SwipeDirection::Right) {
                let slide = if self.language_child.is_some() {
                    &mut self.language_child_slide
                } else {
                    &mut self.language_slide
                };
                let progress = self
                    .settings_back_swipe
                    .unwrap_or(1. - slide.value.clamp(0., 1.));
                let focused = nav.focused;
                if g.swipe_finished(focused) {
                    self.settings_back_swipe = None;
                    slide.velocity = 0.;
                    if g.swipe_committed(progress, SwipeDirection::Right, focused) {
                        self.back(ctx);
                    }
                } else {
                    let progress = g.swipe_progress(progress, SwipeDirection::Right);
                    self.settings_back_swipe = Some(progress);
                    slide.value = motion::follow_slide(slide.value, 1. - progress, dt);
                    slide.velocity = 0.;
                }
                return;
            }
            if g.back || g.menu || (g.active && g.zoom < 0.999) {
                self.dismiss_with_gesture(ctx, &g);
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if controller_list {
                self.controller_input(ctx, &g);
                return;
            }
            if self.developer_open {
                if nav.activate {
                    self.action(ctx, Action::KeyboardTest);
                }
                return;
            }
            self.language_input(&g);
            return;
        }
        // Player overlays consume back locally, never through page transitions.
        let player_overlay = self.page == Page::Playing
            && (self.track_popup.is_some() || self.volume_active || self.scrub.active);
        if player_overlay && g.local_back() {
            self.dismiss_with_gesture(ctx, &g);
            return;
        }
        if self.page == Page::Overview && self.overview_row_menu.is_some() && g.local_back() {
            self.dismiss_with_gesture(ctx, &g);
            return;
        }
        if self.page == Page::Overview && self.overview_row_menu.is_none() {
            let returning = self
                .overview_menu_outgoing
                .is_some_and(|(_, forward)| !forward);
            let in_submenu = returning || !self.overview_menu_history.is_empty();
            if self.overview_menu_drag.is_none() && in_submenu {
                // A submenu handles buttons and pinch locally. Right swipes can scrub its slide.
                if g.local_back()
                    && (returning
                        || !g.swipe_started(SwipeDirection::Right)
                        || g.back
                        || g.menu
                        || g.zoom < 0.999)
                {
                    self.dismiss_with_gesture(ctx, &g);
                    return;
                }
            }
            if self.overview_menu_drag.is_none()
                && !returning
                && !self.back_tracking
                && !self.keyboard_state.visible
                && g.swipe_active
                && (g.zoom - 1.).abs() <= 0.001
            {
                if self.overview_menu_outgoing.is_none() && g.swipe_started(SwipeDirection::Left) {
                    let focused = ctx
                        .data(|d| d.get_temp::<GestureFocus>(GestureFocus::id()))
                        .and_then(|focus| focus.selected);
                    if let Some((_, season)) = self
                        .overview_forward_targets
                        .iter()
                        .find(|(id, _)| Some(*id) == focused)
                    {
                        self.action(ctx, Action::Season(*season));
                        self.overview_menu_slide.target = self.overview_menu_slide.value;
                        self.overview_menu_drag = Some(true);
                    }
                } else if g.swipe_started(SwipeDirection::Right)
                    && !self.overview_menu_history.is_empty()
                {
                    self.back(ctx);
                    self.overview_menu_slide.target = self.overview_menu_slide.value;
                    self.overview_menu_drag = Some(false);
                }
            }
            if let Some(forward) = self.overview_menu_drag {
                let direction = if forward {
                    SwipeDirection::Left
                } else {
                    SwipeDirection::Right
                };
                let progress = self.overview_menu_slide.target;
                let focused = nav.focused;
                if g.swipe_finished(focused) {
                    self.overview_menu_drag = None;
                    self.overview_menu_slide.target = 1.;
                    self.overview_menu_slide.velocity = 0.;
                    if !g.swipe_committed(progress, direction, focused) {
                        if let Some((previous, _)) = self.overview_menu_outgoing {
                            if forward {
                                self.overview_menu_history.pop();
                            } else {
                                self.overview_menu_history.push(self.overview_menu(ctx));
                            }
                            self.slide_overview_menu(ctx, previous, !forward);
                        }
                    }
                } else {
                    let slide = &mut self.overview_menu_slide;
                    slide.target = g.swipe_progress(progress, direction);
                    slide.value = motion::follow_slide(slide.value, slide.target, dt);
                }
                return;
            }
        }
        let can_forward = !self.keyboard_state.visible
            && match self.page {
                Page::Menu => true,
                Page::Grid => !self.visible.is_empty(),
                Page::Detail => self.selected.is_some(),
                _ => false,
            };
        if self.forward_drag
            || (can_forward
                && !self.back_tracking
                && !self.sheet_drag
                && g.swipe_started(SwipeDirection::Left)
                && (g.zoom - 1.).abs() <= 0.001)
        {
            if !self.forward_drag {
                self.forward_drag = true;
                self.forward_preview.target = self.forward_preview.value;
                if self.page == Page::Grid {
                    self.prepare_detail_zoom();
                    let i = motion::index(
                        self.x.target.round() as i32,
                        self.y.target.round() as i32,
                        self.visible.len(),
                    );
                    self.selected = self.visible.get(i).map(|&j| self.items[j].clone());
                }
            }
            let focused = nav.focused;
            if g.swipe_finished(focused) {
                let progress = self.forward_preview.value;
                let gesture_progress = self.forward_preview.target;
                self.forward_drag = false;
                self.forward_preview.target = 0.;
                self.forward_preview.velocity = 0.;
                if can_forward && g.swipe_committed(gesture_progress, SwipeDirection::Left, focused)
                {
                    if self.page == Page::Menu {
                        self.action(ctx, Action::Menu(self.menu_index));
                        if self.page.is_menu_submenu() {
                            self.menu_submenu_slide.value = progress;
                            self.menu_submenu_slide.velocity = 0.;
                            self.menu_submenu_y.value = 1. - progress;
                            self.menu_submenu_y.velocity = 0.;
                        } else if self.page == Page::Grid {
                            self.back_commit = Some((true, progress));
                        }
                    } else if self.page == Page::Grid {
                        let i = motion::index(
                            self.x.target.round() as i32,
                            self.y.target.round() as i32,
                            self.visible.len(),
                        );
                        self.open(ctx, i);
                        self.detail.value = progress;
                        self.detail.velocity = 0.;
                    } else if self.page == Page::Detail {
                        self.detail_action(ctx, 3);
                        self.overview.set(progress);
                        self.overview.target = 1.;
                        self.overview.velocity = 0.;
                    }
                    if self.page != Page::Menu {
                        self.forward_preview.set(0.);
                    }
                }
            } else {
                let preview = &mut self.forward_preview;
                preview.target = g.swipe_progress(preview.target, SwipeDirection::Left);
                preview.value = motion::follow_slide(preview.value, preview.target, dt);
                preview.velocity = 0.;
            }
            return;
        }
        let can_back = !player_overlay && (self.keyboard_state.visible || self.page != Page::Login);
        // Escape/focus loss must always unwind a partially painted back transition.
        if self.back_tracking && (g.back || !nav.focused || !can_back) {
            self.back_tracking = false;
            self.back_swipe = false;
            self.pinch_latched = false;
            self.grid_pinch_zoom = false;
            self.back_preview.target = 0.;
            self.back_preview.velocity = 0.;
            return;
        }
        if self.back_swipe && (g.swipe_released || !g.swipe_active) {
            self.back_preview.velocity = g.swipe_velocity(SwipeDirection::Right);
            self.back_tracking = false;
            if g.horizontal(SwipeDirection::Right)
                .committed(self.back_preview.target, self.back_preview.velocity)
                && can_back
            {
                self.commit_gesture_back(ctx, true);
            }
            self.back_preview.target = 0.;
            self.back_swipe = false;
            return;
        }
        if g.swipe_started(SwipeDirection::Right)
            && !g.swipe_released
            && (g.zoom - 1.).abs() <= 0.001
            && !self.pinch_latched
            && can_back
            && !self.back_swipe
            && !self.back_tracking
        {
            self.back_swipe = true;
            self.back_tracking = true;
            self.back_preview.target = self.back_preview.value;
            self.back_visual_swipe = true;
        }
        if self.back_swipe {
            self.back_preview.target =
                g.swipe_progress(self.back_preview.target, SwipeDirection::Right);
            self.back_preview.value =
                motion::follow_slide(self.back_preview.value, self.back_preview.target, dt);
            self.back_preview.velocity = g.swipe_velocity(SwipeDirection::Right);
            return;
        }
        let pinch = g.pinch_back();
        if pinch.released || (self.back_tracking && !pinch.active) {
            self.grid_pinch_zoom = false;
            if self.back_tracking {
                if let Some(velocity) = pinch.velocity {
                    self.back_preview.velocity = velocity.clamp(-5., 5.);
                }
            }
            if pinch.committed(self.back_preview.target, self.back_preview.velocity)
                && self.back_tracking
                && !self.pinch_latched
                && can_back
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
            if self.page == Page::Detail
                && !self.back_tracking
                && (self.grid_pinch_zoom || g.zoom > 1. || self.detail_zoom.target > 1.001)
            {
                self.grid_pinch_zoom = true;
                self.detail_zoom.target = (self.detail_zoom.target * g.zoom).clamp(1., MAX_ZOOM);
                return;
            }
            if can_back
                && (self.back_tracking
                    || (!self.grid_pinch_zoom
                        && g.zoom < 1.
                        && (self.page != Page::Grid
                            || self.zoom.target <= 0.321 && self.zoom.value <= 0.325)))
            {
                if !self.back_tracking {
                    self.back_preview.target = self.back_preview.value;
                    self.back_tracking = true;
                }
                self.back_preview.target = pinch.progress(self.back_preview.target);
                self.back_preview.value =
                    motion::follow_slide(self.back_preview.value, self.back_preview.target, dt);
                self.back_preview.velocity = pinch.velocity(self.back_preview.velocity, dt);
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
            if self.keyboard_state.visible {
                self.keyboard_state.visible = false;
                return;
            }
            self.back(ctx);
            return;
        }
        // Filter gestures use the opposite sign from the raw wheel delta.
        if matches!(self.page, Page::Grid | Page::Filter) && !self.keyboard_state.visible {
            let vertical = g.vertical(ctx.screen_rect().height() * 0.45, VerticalDirection::Down);
            if vertical.active && (self.sheet_drag || vertical.delta != 0.) {
                if !self.sheet_drag {
                    if self.page == Page::Grid && g.sheet_delta <= 0. {
                        return;
                    }
                    self.sheet_started_closed = self.page == Page::Grid;
                    if self.page == Page::Grid {
                        self.action(ctx, Action::Filter);
                    }
                    self.sheet_drag = true;
                    self.sheet.target = self.sheet.value;
                    self.sheet_velocity = self.sheet.velocity.clamp(-5., 5.);
                }
                if vertical.delta != 0. {
                    self.sheet.target = vertical.progress(self.sheet.target);
                    // A supplied device velocity replaces the estimated value below.
                    self.sheet_velocity = input::TransitionGesture {
                        velocity: None,
                        ..vertical
                    }
                    .velocity(self.sheet_velocity, dt);
                }
                if let Some(velocity) = vertical.velocity {
                    self.sheet_velocity = velocity.clamp(-5., 5.);
                }
                self.sheet.value = motion::follow_slide(self.sheet.value, self.sheet.target, dt);
                return;
            }
            if self.sheet_drag && vertical.released {
                self.sheet_drag = false;
                if let Some(velocity) = vertical.velocity {
                    self.sheet_velocity = velocity.clamp(-5., 5.);
                }
                let close = if vertical.cancelled {
                    self.sheet_started_closed
                } else {
                    g.vertical(ctx.screen_rect().height() * 0.45, VerticalDirection::Up)
                        .committed(1. - self.sheet.target, -self.sheet_velocity)
                };
                if close {
                    self.back(ctx);
                }
                self.sheet.target = if close { 0. } else { 1. };
                self.sheet.velocity = 0.;
                return;
            }
        }
        if g.menu && matches!(self.page, Page::Grid | Page::Filter) {
            self.action(ctx, Action::Filter);
            return;
        }
        if self.page == Page::Grid {
            let shortcut = match nav.number {
                Some(3) => Action::Filter,
                Some(1) => Action::Zoom(0.8),
                Some(2) => Action::Zoom(1.25),
                _ => Action::None,
            };
            if !matches!(shortcut, Action::None) {
                self.pending_open = None;
                self.action(ctx, shortcut);
                return;
            }
        }
        let (up, down, left, right) = (
            nav.directional(Direction::Up).active,
            nav.directional(Direction::Down).active,
            nav.directional(Direction::Left).active,
            nav.directional(Direction::Right).active,
        );
        let enter = if self.page == Page::Playing || (self.page == Page::Overview && self.browsing)
        {
            nav.enter_once || nav.pointer_pressed
        } else {
            nav.activate
        };
        let (space, mouse) = (nav.space, nav.any_pointer_pressed);
        let generic = matches!(
            self.page,
            Page::Login | Page::Filter | Page::Overview | Page::Settings | Page::KeyboardTest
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
            if self.page == Page::Overview && self.browsing {
                nav.enter_once
            } else {
                nav.enter
            },
        );
        let key = GestureFocus::id();
        ctx.data_mut(|d| {
            let f = d.get_temp_mut_or_default::<GestureFocus>(key);
            f.enabled = generic;
            f.activate = generic && enter;
            #[cfg(target_arch = "wasm32")]
            {
                f.direct_pointer = direct_pointer;
                if direct_pointer {
                    f.activate = generic && keyboard_enter;
                }
            }
            if generic && self.keyboard_state.visible {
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
                if self.page == Page::Overview && self.browsing {
                    delta.y -= g.sheet_delta;
                }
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
                    if let Some((selected, origin)) =
                        f.targets.iter().find(|(id, _)| Some(*id) == f.selected)
                    {
                        let origin = origin.center();
                        let menu_vertical = dir.y != 0.
                            && matches!(self.page, Page::Settings | Page::Filter | Page::Overview);
                        let list = f.menu_list.filter(|_| menu_vertical);
                        let neighbor = list.and_then(|list| list.neighbor(*selected, dir.y > 0.));
                        let next = f
                            .targets
                            .iter()
                            .filter_map(|(id, rect)| {
                                let offset = rect.center() - origin;
                                let forward = offset.dot(dir);
                                let side = (offset - dir * forward).length();
                                // Filter tabs form a horizontal row above the
                                // search field. At the final tab, do not let a
                                // rightward move fall diagonally into that field.
                                if self.page == Page::Filter
                                    && dir.x != 0.
                                    && dir.y == 0.
                                    && side > 36.
                                {
                                    return None;
                                }
                                (forward > 1.).then_some((*id, forward + side * 4.))
                            })
                            .min_by(|a, b| a.1.total_cmp(&b.1));

                        if let Some((list, row)) = list.zip(neighbor) {
                            self.list_offset = list.reveal(row);
                            f.selected = Some(list.id(row));
                        } else if let Some((id, _)) = next {
                            if let Some(list) = list {
                                if let Some(row) = (list.offset
                                    ..(list.offset + list.count).min(list.len))
                                    .find(|&row| list.id(row) == id)
                                {
                                    self.list_offset = list.reveal(row);
                                }
                            }
                            f.selected = Some(id);
                        } else if menu_vertical && (up || down) {
                            let edge = f
                                .targets
                                .iter()
                                .min_by(|(_, a), (_, b)| {
                                    (a.center().y * dir.y)
                                        .total_cmp(&(b.center().y * dir.y))
                                        .then_with(|| {
                                            (a.center().x - origin.x)
                                                .abs()
                                                .total_cmp(&(b.center().x - origin.x).abs())
                                        })
                                })
                                .map(|(id, _)| *id);
                            if let Some(list) = list {
                                let row = if dir.y > 0. { 0 } else { list.len - 1 };
                                let visible_edge = if dir.y > 0. {
                                    list.offset
                                } else {
                                    list.offset + list.count - 1
                                };
                                if edge == Some(list.id(visible_edge)) {
                                    self.list_offset = list.reveal(row);
                                    f.selected = Some(list.id(row));
                                } else {
                                    f.selected = edge;
                                }
                            } else {
                                f.selected = edge;
                            }
                        }
                    }
                }
            }
            f.targets.clear();
            f.menu_list = None;
        });
        if self.page == Page::Playing && g.menu {
            self.back(ctx);
            return;
        }
        if self.page != Page::Grid
            || self.detail.value > 0.001
            || (g.zoom - 1.).abs() > 0.001
            || g.swipe_active
            || g.sheet_active
        {
            self.grid_touch_pan = false;
        }
        match self.page {
            Page::Grid => {
                let scale = ctx.screen_rect().height() / 810.;
                let cell_width = (142. * self.zoom.value * scale).max(10.);
                let cell_height = (210. * self.zoom.value * scale).max(10.);
                let direction = if self.invert_grid_pan { -1. } else { 1. };
                if (g.zoom - 1.).abs() > 0.001 {
                    self.pending_open = None;
                    self.grid_pinch_zoom = true;
                    self.action(ctx, Action::Zoom(g.zoom));
                }
                if self.detail.value <= 0.001 && g.pan.length_sq() > 0.01 {
                    self.pending_open = None;
                    let delta = direction * vec2(g.pan.x / cell_width, g.pan.y / cell_height);
                    self.x.target += delta.x;
                    self.y.target += delta.y;
                    self.grid_touch_pan = true;
                }
                if g.finger_released && std::mem::take(&mut self.grid_touch_pan) {
                    let velocity = direction
                        * vec2(
                            g.pan_release_velocity.x / cell_width,
                            g.pan_release_velocity.y / cell_height,
                        );
                    self.x.target = (self.x.target + (velocity.x * 0.14).clamp(-2.5, 2.5)).round();
                    self.y.target = (self.y.target + (velocity.y * 0.14).clamp(-2.5, 2.5)).round();
                    if velocity.x != 0. {
                        self.x.velocity = velocity.x.clamp(-18., 18.);
                    }
                    if velocity.y != 0. {
                        self.y.velocity = velocity.y.clamp(-18., 18.);
                    }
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
                    self.focus(i);
                }
                if enter && self.visible.is_empty() {
                    self.action(ctx, Action::Filter);
                }
            }
            Page::Menu | Page::ContinueWatching | Page::Detail => {
                let step = nav.step(&mut self.scroll_acc, g.pan.y, 35.000_004);
                if self.page == Page::Menu {
                    let count = self.libraries.len() + MENU_SUBMENUS.len();
                    self.menu_index = if up || down {
                        motion::wrap_selection(self.menu_index, step, count)
                    } else {
                        (self.menu_index as i32 + step).clamp(0, count as i32 - 1) as usize
                    };
                    if enter {
                        self.action(ctx, Action::Menu(self.menu_index));
                    }
                } else if self.page == Page::ContinueWatching {
                    let next = if up || down {
                        motion::wrap_selection(self.resume.index, step, self.resume.items.len())
                    } else {
                        (self.resume.index as i32 + step)
                            .clamp(0, self.resume.items.len().saturating_sub(1) as i32)
                            as usize
                    };
                    if self.resume.index.abs_diff(next) > 1 {
                        let shift = next as f32 - self.resume.scroll.value;
                        for art in self
                            .resume
                            .art
                            .iter_mut()
                            .chain(self.resume.art_previous.iter_mut())
                        {
                            art.row += shift;
                        }
                        self.resume.scroll.set(next as f32);
                    }
                    self.resume.index = next;
                    if enter {
                        if let Some(item) = self.resume.items.get(self.resume.index).cloned() {
                            self.begin_play(ctx, item, true);
                        } else if self.resume.failed {
                            self.refresh_resume_items(ctx);
                        }
                    }
                } else {
                    if step != 0 {
                        self.detail_index = if up || down {
                            motion::wrap_selection(self.detail_index, step, 5)
                        } else {
                            (self.detail_index as i32 + step).clamp(0, 4) as usize
                        };
                        if let Some(item) = &self.selected {
                            self.detail_selections
                                .insert(item.id.clone(), self.detail_index);
                        }
                    }
                    if enter {
                        self.detail_action(ctx, self.detail_index);
                    }
                }
            }
            Page::Filter | Page::Overview => {}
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
                                let step = self.playback_pan.y.signum() as i32;
                                *selected = if up || down {
                                    motion::wrap_selection(*selected, step, rows.len())
                                } else {
                                    (*selected as i32 + step)
                                        .clamp(0, rows.len().saturating_sub(1) as i32)
                                        as usize
                                };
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
                                if self.scrub.active {
                                    self.finish_scrub(true);
                                } else if let Some(p) = &mut self.player {
                                    let resume = !p.paused;
                                    if p.cmd(&["set", "pause", "yes"]).is_ok() {
                                        p.paused = true;
                                        self.scrub.resume = resume;
                                        self.scrub.active = true;
                                        self.scrub.target = p.position.clamp(0., p.duration);
                                        self.scrub.generation =
                                            self.scrub.generation.wrapping_add(1);
                                        self.scrub.requested = None;
                                        self.scrub.preview = None;
                                        self.scrub.changed = self.clock;
                                    }
                                }
                            }
                            _ => {}
                        }
                    } else if self.scrub.active {
                        let dx = g.pan.x as f64;
                        let speed = dx.abs() / (dt as f64).max(0.008);
                        let gain = (speed / 250.).clamp(1., 12.);
                        let delta = dx * 0.12 * gain + 10. * (right as i32 - left as i32) as f64;
                        if delta != 0. {
                            if let Some(p) = &self.player {
                                self.scrub.target =
                                    (self.scrub.target + delta).clamp(0., p.duration.max(0.));
                                self.scrub.changed = self.clock;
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
                                        let previous = p.volume;
                                        p.set_volume(previous + 5. * d.x.signum() as f64);
                                        if p.volume != previous {
                                            if let Err(e) = platform::save("volume.json", &p.volume)
                                            {
                                                self.notify(format!("Could not save volume: {e}"));
                                            }
                                        }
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
                    if space && !self.scrub.active {
                        self.action(ctx, Action::Toggle);
                    }
                }
            }
            _ => {}
        }
        if self.keyboard_state.visible {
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

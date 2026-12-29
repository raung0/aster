//! Page navigation, back handling, and state reset operations.

use super::*;

impl App {
    /// Handle Back from the most local open interaction outward to its page.
    pub(super) fn back(&mut self, ctx: &Context) {
        self.back_tracking = false;
        self.back_swipe = false;
        self.back_preview.set(0.);
        self.back_commit = None;
        if self.keyboard_state.visible {
            self.keyboard_state.visible = false;
            self.reset_keyboard();
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.controller_open {
            if self.controller_popup_open() {
                self.controller_qr_slide.target = 0.;
            } else {
                self.controller_open = false;
            }
            ctx.data_mut(|d| d.remove::<GestureFocus>(GestureFocus::id()));
            self.focus_pan = Vec2::ZERO;
            return;
        }
        if self.page == Page::Settings && self.developer_open {
            self.developer_open = false;
            ctx.data_mut(|d| d.remove::<GestureFocus>(GestureFocus::id()));
            return;
        }
        if self.language_menu.is_some() {
            self.close_language_menu();
            return;
        }
        match self.page {
            Page::Playing => {
                if self.scrub.active {
                    self.finish_scrub(false);
                } else if self.volume_active {
                    self.volume_active = false;
                    self.playback_pan = Vec2::ZERO;
                } else if self.track_popup.take().is_some() {
                    self.playback_pan = Vec2::ZERO;
                } else {
                    self.exit_play();
                }
            }
            Page::Overview => {
                self.overview_row_press = None;
                if let Some(menu) = self.overview_row_menu.take() {
                    let row = menu.0;
                    self.overview_row_menu_outgoing = Some(menu);
                    ctx.request_repaint();
                    self.overview_menu_focus = Some(row);
                    self.focus_pan = Vec2::ZERO;
                    return;
                }
                if self
                    .overview_menu_outgoing
                    .is_some_and(|(_, forward)| !forward)
                {
                    self.overview_back_queued = true;
                } else if let Some(parent) = self.overview_menu_history.pop() {
                    self.slide_overview_menu(ctx, parent, false);
                } else {
                    self.page = Page::Detail;
                }
            }
            Page::Detail => {
                self.stop_video();
                self.page = Page::Grid;
            }
            Page::Filter => {
                self.keyboard_state.visible = false;
                self.page = self.filter_from;
            }
            Page::Grid => {
                // Invalidate any outstanding item request before restoring the parent grid.
                self.remember_grid();
                self.request += 1;
                self.busy = false;
                self.pending_open = None;
                if let Some(parent) = self.library_history.pop() {
                    self.grid_key = parent.key;
                    self.items = parent.items;
                    self.library_name = parent.name;
                    self.query.clear();
                    self.genre = None;
                    self.favorite_only = false;
                    self.rebuild();
                    self.restore_grid();
                } else {
                    self.page = Page::Menu;
                }
            }
            Page::KeyboardTest => {
                self.keyboard_state.visible = false;
                self.reset_keyboard();
                self.page = Page::Settings;
            }
            Page::Settings | Page::ContinueWatching => self.page = Page::Menu,
            Page::Menu => {
                self.quit_open = !self.quit_open;
                if self.quit_open {
                    self.quit_index = 1;
                    self.quit_scroll.set(1.);
                }
            }
            Page::Login => {
                // Back dismisses an active quick connect login.
                self.quick_connect = None;
            }
        }
    }

    /// Resolve a menu index that falls after the library entries.
    pub(super) fn menu_submenu_at(&self, index: usize) -> Option<Page> {
        MENU_SUBMENUS
            .get(index.checked_sub(self.libraries.len())?)
            .map(|&(page, _)| page)
    }

    pub(super) fn action(&mut self, ctx: &Context, a: Action) {
        if !matches!(a, Action::None) {
            ctx.request_repaint();
        }
        match a {
            Action::None => {}
            Action::Back => self.back(ctx),
            Action::Login => self.login(ctx),
            Action::QuickConnect => self.quick_connect_toggle(ctx),
            Action::Developer => {
                if cfg!(debug_assertions) {
                    self.developer_open = true;
                    self.settings_column_kind = SettingsColumn::Developer;
                    self.language_parent_scroll.set(0.);
                }
            }
            Action::KeyboardTest => {
                if cfg!(debug_assertions) {
                    self.page = Page::KeyboardTest;
                    self.keyboard_state.field = Field::Test;
                    self.reset_keyboard();
                    self.keyboard_state.visible = true;
                }
            }
            Action::Field(f) => {
                self.reset_keyboard();
                self.keyboard_state.field = f;
                self.keyboard_state.visible = true;
            }
            Action::Key(k) => self.keyboard_text(&k),
            Action::Menu(i) => {
                self.menu_index = i;
                if let Some(lib) = self.libraries.get(i).cloned() {
                    self.request_items(ctx, lib.id, lib.name.to_lowercase());
                } else if let Some(page) = self.menu_submenu_at(i) {
                    self.page = page;
                    if page == Page::ContinueWatching {
                        self.refresh_resume_items(ctx);
                    }
                }
            }
            Action::Detail(i) => self.detail_action(ctx, i),
            Action::Filter => {
                if self.page != Page::Filter {
                    self.filter_from = self.page;
                    self.page = Page::Filter;
                    self.filter = Filter::Search;
                    self.keyboard_state.field = Field::Search;
                    self.keyboard_state.visible = false;
                    self.list_offset = 0;
                } else {
                    self.back(ctx);
                }
            }
            Action::FilterTab(f) => {
                self.filter = f;
                self.list_offset = 0;
                self.keyboard_state.visible = false;
            }
            Action::SearchResult(i) => {
                self.page = Page::Grid;
                self.keyboard_state.visible = false;
                self.focus(i);
            }
            Action::OpenList(item) => self.open_library_child(ctx, item),
            Action::Genre(_) | Action::FavoriteFilter | Action::All => {
                self.favorite_only = matches!(a, Action::FavoriteFilter);
                self.genre = match a {
                    Action::Genre(genre) => Some(genre),
                    _ => None,
                };
                self.query.clear();
                self.rebuild();
                self.page = Page::Grid;
            }
            Action::Logout => self.logout(ctx),
            Action::ToggleFull => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
                }
                #[cfg(target_arch = "wasm32")]
                if let Err(error) = platform::toggle_fullscreen() {
                    self.notify(error);
                }
            }
            Action::Quit => {
                #[cfg(not(target_arch = "wasm32"))]
                ctx.send_viewport_cmd(ViewportCommand::Close);
                #[cfg(target_arch = "wasm32")]
                {
                    if self.page == Page::Playing {
                        self.exit_play();
                    }
                    self.stop_video();
                    self.quit_open = false;
                    if let Some(window) = web_sys::window() {
                        let _ = window.close();
                    }
                    self.notify("Close this tab to quit aster");
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Action::Controller => self.open_controller(),
            Action::LanguageMenu(sub) => {
                self.settings_column_kind = SettingsColumn::Language;
                self.language_menu = Some(sub);
                self.language_index = self.language_focus[sub as usize];
                self.language_parent_scroll.set(self.language_index as f32);
            }
            Action::TrailerToggle => self.autoplay_trailer = !self.autoplay_trailer,
            Action::InvertGridPan => {
                self.invert_grid_pan = !self.invert_grid_pan;
                if let Err(e) = platform::save("grid-pan.json", &self.invert_grid_pan) {
                    self.notify(format!("Could not save grid preference: {e}"));
                }
            }
            Action::ReadMore => self.expanded = !self.expanded,
            Action::Season(s) => {
                if self.page == Page::Overview {
                    self.overview_menu_history.push(self.overview_menu(ctx));
                    self.slide_overview_menu(
                        ctx,
                        OverviewMenu {
                            browsing: true,
                            season: s,
                            offset: 0,
                            focus: None,
                        },
                        true,
                    );
                }
            }
            Action::ItemFlag(item, flag) => self.toggle_item_flag(ctx, item, flag),
            Action::Play(i, r) => {
                self.overview_row_menu = None;
                self.begin_play(ctx, i, r);
            }
            Action::Toggle => {
                if let Some(p) = &mut self.player {
                    p.toggle();
                }
            }
            Action::Relative(t) => {
                if let Some(p) = &mut self.player {
                    p.relative(t);
                }
            }
            Action::Audio | Action::Subtitle => {
                let subtitles = matches!(a, Action::Subtitle);
                if let Some(p) = &self.player {
                    let rows = p.tracks(subtitles);
                    let selected = rows.iter().position(|row| row.2).unwrap_or(0);
                    self.track_popup = Some((subtitles, selected, rows));
                }
            }
            Action::Zoom(z) => self.zoom.target = (self.zoom.target * z).clamp(0.32, MAX_ZOOM),
        }
    }
}

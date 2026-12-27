//! Library navigation history and poster-grid position restoration.

use super::*;

pub(super) struct LibraryPage {
    pub(super) items: Vec<Item>,
    pub(super) name: String,
    pub(super) key: Option<String>,
}

pub(super) struct GridPosition {
    pub(super) item_id: String,
    position: Vec2,
}

impl GridPosition {
    pub(super) fn resolve(&self, index: usize, len: usize) -> Vec2 {
        let (x, y) = motion::nearest(index, len, self.position.x, self.position.y);
        vec2(x, y)
    }
}

impl App {
    pub(super) fn open_library_child(&mut self, ctx: &Context, item: Item) {
        self.library_history.push(LibraryPage {
            items: self.items.clone(),
            name: self.library_name.clone(),
            key: self.grid_key.clone(),
        });
        self.request_items(ctx, item.id, item.name);
    }

    pub(super) fn remember_grid(&mut self) {
        if let Some(key) = self.grid_key.clone() {
            let i = motion::index(
                self.x.target.round() as i32,
                self.y.target.round() as i32,
                self.visible.len(),
            );
            if let Some(item) = self.visible.get(i).and_then(|j| self.items.get(*j)) {
                self.grid_positions.insert(
                    key,
                    GridPosition {
                        item_id: item.id.clone(),
                        position: vec2(self.x.target, self.y.target),
                    },
                );
            }
        }
    }
    pub(super) fn restore_grid(&mut self) {
        self.grid_touch_pan = false;
        self.x.set(0.);
        self.y.set(0.);
        self.zoom.set(1.);
        if let Some(position) = self
            .grid_key
            .as_ref()
            .and_then(|key| self.grid_positions.get(key))
        {
            if let Some(i) = self
                .visible
                .iter()
                .position(|j| self.items[*j].id == position.item_id)
            {
                let position = position.resolve(i, self.visible.len());
                self.x.set(position.x);
                self.y.set(position.y);
            }
        }
    }
    pub(super) fn request_items(&mut self, ctx: &Context, parent: String, label: String) {
        if let Some(api) = self.session.clone() {
            if matches!(self.page, Page::Grid | Page::Detail | Page::Filter) {
                self.remember_grid();
            }
            self.grid_key = Some(parent.clone());
            self.request += 1;
            let id = self.request;
            self.busy = true;
            self.library_name = label;
            self.page = Page::Grid;
            self.items.clear();
            self.visible.clear();
            self.filter_cards.clear();
            self.filter_from_cards.clear();
            self.selected = None;
            self.pending_open = None;
            self.query.clear();
            self.genre = None;
            self.favorite_only = false;
            self.x.set(0.);
            self.y.set(0.);
            if let Some(items) = self.warm_libraries.get(&parent) {
                self.items = items.to_vec();
                self.rebuild();
                self.restore_grid();
            }
            self.job(ctx, async move {
                Reply::Items(id, api.collection(Some(&parent), "").await)
            });
        }
    }
    pub(super) fn rebuild(&mut self) {
        let q = self.query.to_lowercase();
        let old = self.visible.clone();
        let focused = old
            .get(motion::index(
                self.x.target.round() as i32,
                self.y.target.round() as i32,
                old.len(),
            ))
            .copied();
        self.visible = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| {
                (q.is_empty()
                    || i.name.to_lowercase().contains(&q)
                    || i.genres.iter().any(|g| g.to_lowercase().contains(&q)))
                    && self.genre.as_ref().is_none_or(|g| i.genres.contains(g))
                    && (!self.favorite_only || i.user_data.is_favorite)
            })
            .map(|(i, _)| i)
            .collect();
        if self.page == Page::Filter && old != self.visible {
            self.filter_from_cards = self.filter_cards.clone();
            self.filter_started = self.clock;
            self.pending_open = None;
            if let Some(i) = focused.and_then(|j| self.visible.iter().position(|v| *v == j)) {
                let (x, y) = motion::nearest(i, self.visible.len(), self.x.value, self.y.value);
                self.x.set(x);
                self.y.set(y);
            } else {
                self.x.set(0.);
                self.y.set(0.);
            }
        }
        self.list_offset = 0;
    }
    pub(super) fn focus(&mut self, i: usize) {
        if i >= self.visible.len() {
            return;
        }
        let (x, y) = motion::nearest(i, self.visible.len(), self.x.value, self.y.value);
        self.x.target = x;
        self.y.target = y;
        self.pending_open = Some(i);
    }
    pub(super) fn open(&mut self, ctx: &Context, i: usize) {
        let Some(&j) = self.visible.get(i) else {
            return;
        };
        let item = self.items[j].clone();
        self.prepare_detail_zoom();
        self.selected = Some(item.clone());
        self.title_marquee_started = self.clock;
        self.episodes.clear();
        self.seasons.clear();
        self.preview = None;
        self.preview_previous = None;
        self.browsing = false;
        self.overview_row_press = None;
        self.overview_row_menu = None;
        self.overview_row_menu_outgoing = None;
        self.overview_row_slide.set(0.);
        self.overview_menu_history.clear();
        self.overview_menu_outgoing = None;
        self.overview_menu_focus = None;
        self.overview_forward_targets.clear();
        self.overview_menu_drag = None;
        self.overview_back_queued = false;
        self.overview_menu_slide.set(1.);
        self.expanded = false;
        self.detail_index = self.detail_selections.get(&item.id).copied().unwrap_or(0);
        self.season = None;
        self.page = Page::Detail;
        self.trailer_requested = false;
        if item.kind == "Series" {
            if let Some(api) = self.session.clone() {
                let id = item.id.clone();
                let season_api = api.clone();
                let season_id = id.clone();
                self.job(ctx, async move {
                    Reply::Seasons(season_id.clone(), season_api.seasons(&season_id).await)
                });
                self.job(ctx, async move {
                    Reply::Episodes(id.clone(), api.episodes(&id).await)
                });
            }
        }
    }

    pub(super) fn prepare_detail_zoom(&mut self) {
        if self.detail.value <= 0.001 {
            self.detail_zoom.set(MAX_ZOOM);
        } else {
            self.detail_zoom.target = MAX_ZOOM;
        }
    }

    pub(super) fn rendered_grid_zoom(&self) -> f32 {
        egui::lerp(
            self.zoom.value..=self.detail_zoom.value,
            self.detail.value.clamp(0., 1.),
        )
        .clamp(0.32, MAX_ZOOM)
    }
    pub(super) fn load_trailer(&mut self, ctx: &Context) {
        if self.trailer_requested || !self.autoplay_trailer {
            return;
        }
        self.trailer_requested = true;
        if let (Some(api), Some(item)) = (self.session.clone(), self.selected.clone()) {
            if matches!(item.kind.as_str(), "Movie" | "Series") {
                let id = item.id;
                self.job(ctx, async move {
                    Reply::Trailer(id.clone(), api.trailers(&id).await)
                });
            }
        }
    }
    pub(super) fn refresh_resume_items(&mut self, ctx: &Context) {
        if let Some(api) = self.session.clone().filter(|_| !self.resume.loading) {
            self.resume.loading = true;
            self.resume.failed = false;
            let generation = self.image_generation;
            self.job(ctx, async move {
                Reply::ResumeItems(generation, api.resume_items().await)
            });
        }
    }
    pub(super) fn warm_menu(&mut self, ctx: &Context) {
        if self.page != Page::Menu {
            return;
        }
        let Some(api) = self.session.clone() else {
            return;
        };
        let Some(lib) = self.libraries.get(self.menu_index).cloned() else {
            return;
        };
        if self.warm_requested.insert(lib.id.clone()) {
            let generation = self.image_generation;
            let lib_id = lib.id.clone();
            self.job(ctx, async move {
                Reply::WarmLibrary(
                    generation,
                    lib_id.clone(),
                    api.collection(Some(&lib_id), "").await,
                )
            });
        }
        if !self.artwork.can_prefetch() {
            return;
        }
        if let Some(items) = self.warm_libraries.get(&lib.id).cloned() {
            let count = items.len().min(64);
            let center = self
                .grid_positions
                .get(&lib.id)
                .and_then(|position| items.iter().position(|item| item.id == position.item_id))
                .unwrap_or(0);
            for offset in 0..count {
                if !self.artwork.can_prefetch() {
                    break;
                }
                let index = (center + items.len() + offset - count / 2) % items.len();
                self.image(&items[index], "Primary");
            }
        }
    }
    pub(super) fn current_episode(&self) -> Option<Item> {
        self.episodes
            .iter()
            .find(|e| e.user_data.playback_position_ticks > 0 && !e.user_data.played)
            .or_else(|| self.episodes.iter().find(|e| !e.user_data.played))
            .or_else(|| self.episodes.first())
            .cloned()
    }
    pub(super) fn detail_action(&mut self, ctx: &Context, i: usize) {
        let Some(item) = self.selected.clone() else {
            return;
        };
        match i {
            0 | 1 if item.kind == "Series" => {
                if let Some(e) = self.current_episode() {
                    self.begin_play(ctx, e, i == 0);
                } else {
                    self.notify("Episodes are not available yet.");
                }
            }
            0 | 1 if item.container() => {
                self.stop_video();
                self.open_library_child(ctx, item);
            }
            0 | 1 => self.begin_play(ctx, item, i == 0),
            2 => {
                if let Some(api) = self.session.clone() {
                    let mut changed = item.clone();
                    changed.user_data.is_favorite = !changed.user_data.is_favorite;
                    self.update_item(changed);
                    self.job(ctx, async move { Reply::Notice(api.favorite(&item).await) });
                }
            }
            3 => {
                self.stop_video();
                self.page = Page::Overview;
            }
            4 => {
                if let Some(api) = self.session.clone() {
                    let mut changed = item.clone();
                    changed.user_data.played = !changed.user_data.played;
                    self.update_item(changed);
                    self.job(ctx, async move { Reply::Notice(api.watched(&item).await) });
                }
            }
            _ => {}
        }
    }
    pub(super) fn toggle_item_flag(&mut self, ctx: &Context, item: Item, flag: ItemFlag) {
        let Some(api) = self.session.clone() else {
            return;
        };
        let mut changed = item.clone();
        match flag {
            ItemFlag::Favorite => changed.user_data.is_favorite = !item.user_data.is_favorite,
            ItemFlag::Watched => {
                changed.user_data.played = !item.user_data.played;
                if item.kind == "Season" {
                    for episode in &mut self.episodes {
                        if episode.parent_index_number == item.index_number {
                            episode.user_data.played = changed.user_data.played;
                        }
                    }
                }
            }
        }
        self.update_item(changed);
        self.job(ctx, async move {
            Reply::Notice(match flag {
                ItemFlag::Favorite => api.favorite(&item).await,
                ItemFlag::Watched => api.watched(&item).await,
            })
        });
    }

    pub(super) fn update_item(&mut self, changed: Item) {
        for i in self
            .items
            .iter_mut()
            .chain(self.selected.iter_mut())
            .chain(&mut self.seasons)
            .chain(&mut self.episodes)
        {
            if i.id == changed.id {
                *i = changed.clone();
            }
        }
    }
}

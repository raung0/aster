//! Background request messages and session restoration.

use super::*;

pub(super) type JResult<T> = Result<T, String>;

/// Results returned from asynchronous network, artwork, and player requests.
pub(super) enum Reply {
    #[cfg(all(target_arch = "wasm32", not(feature = "webos")))]
    ConfiguredServer(Option<String>),
    Login(JResult<(Jellyfin, Vec<Item>)>),
    Languages(u64, JResult<Vec<jellyfin::Language>>),
    Items(u64, JResult<Vec<Item>>),
    WarmLibrary(u64, String, JResult<Vec<Item>>),
    Episodes(String, JResult<Vec<Item>>),
    Seasons(String, JResult<Vec<Item>>),
    Trailer(String, JResult<Vec<Item>>),
    Image(String, JResult<ColorImage>),
    Notice(JResult<()>),
    Flag(u64, Item, ItemFlag, JResult<()>),
    ScrubPreview(u64, i64, JResult<ColorImage>),
    ResumeItems(u64, JResult<Vec<Item>>),
    Playlists(u64, JResult<Vec<Item>>),
}
impl App {
    /// Run a request on a native worker thread and wake egui when it completes.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn job(
        &self,
        ctx: &Context,
        task: impl std::future::Future<Output = Reply> + Send + 'static,
    ) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(platform::run_io(task));
            ctx.request_repaint();
        });
    }

    /// Run a request on the browser task queue and wake egui when it completes.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn job(
        &self,
        ctx: &Context,
        task: impl std::future::Future<Output = Reply> + 'static,
    ) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let _ = tx.send(task.await);
            ctx.request_repaint();
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn restore_session(&mut self, ctx: &Context) {
        if let Some(saved) = jellyfin::SavedSession::load() {
            self.server = saved.server.clone();
            self.username = saved.username.clone();
            self.resume_saved_session(ctx, saved);
        }
    }

    #[cfg(all(target_arch = "wasm32", not(feature = "webos")))]
    pub(crate) fn restore_session(&mut self, ctx: &Context) {
        self.busy = true;
        self.job(ctx, async {
            Reply::ConfiguredServer(platform::configured_server().await)
        });
    }

    #[cfg(all(target_arch = "wasm32", feature = "webos"))]
    pub(crate) fn restore_session(&mut self, ctx: &Context) {
        if let Some(saved) = jellyfin::SavedSession::load() {
            self.server = saved.server.clone();
            self.username = saved.username.clone();
            self.resume_saved_session(ctx, saved);
        }
    }

    fn resume_saved_session(&mut self, ctx: &Context, saved: jellyfin::SavedSession) {
        self.busy = true;
        self.job(ctx, async move {
            Reply::Login(load_libraries(Jellyfin::restore(saved)).await)
        });
    }

    pub(super) fn login(&mut self, ctx: &Context) {
        if self.busy {
            return;
        }
        #[cfg(all(target_arch = "wasm32", not(feature = "webos")))]
        if self.server.is_empty() {
            self.notify("Jellyfin server is missing from url.txt");
            return;
        }
        self.busy = true;
        let s = self.server.clone();
        let u = self.username.clone();
        let p = self.password.clone();
        self.job(ctx, async move {
            Reply::Login(load_libraries(Jellyfin::connect(&s, &u, &p).await).await)
        });
    }

    pub(super) fn replies(&mut self, ctx: &Context) {
        // Keep bursts of decoded artwork from monopolizing the UI frame.
        let started = Instant::now();
        let mut uploaded = false;
        while !uploaded && started.elapsed().as_millis() < 3 {
            let Ok(reply) = self.rx.try_recv() else { break };
            match reply {
                #[cfg(all(target_arch = "wasm32", not(feature = "webos")))]
                Reply::ConfiguredServer(server) => {
                    self.busy = false;
                    if let Some(server) = server {
                        self.server = server;
                        if let Some(saved) = jellyfin::SavedSession::load() {
                            self.username = saved.username.clone();
                            if saved.server.trim_end_matches('/')
                                == self.server.trim_end_matches('/')
                            {
                                self.resume_saved_session(ctx, saved);
                            }
                        }
                    } else {
                        self.notify("Jellyfin server is missing from url.txt");
                    }
                }
                Reply::Login(r) => {
                    self.busy = false;
                    match r {
                        Ok((a, l)) => {
                            self.password.clear();
                            self.session = Some(a.clone());
                            self.libraries = l;
                            self.menu_index = 0;
                            let generation = self.image_generation;
                            let language_api = a.clone();
                            self.job(ctx, async move {
                                Reply::Languages(generation, language_api.languages().await)
                            });
                            self.job(ctx, async move {
                                Reply::Playlists(generation, a.collection(None, "Playlist").await)
                            });
                            self.page = Page::Menu;
                            self.keyboard_state.visible = false;
                            match self.session.as_ref().unwrap().saved(&self.username).save() {
                                Ok(()) => {
                                    self.status.clear();
                                }
                                Err(_) => self.notify("Could not save session"),
                            }
                        }
                        Err(e) => self.notify(e),
                    }
                }
                Reply::Languages(generation, result) => {
                    if generation == self.image_generation && self.session.is_some() {
                        match result {
                            Ok(languages) => self.languages = languages,
                            Err(e) => self.notify(format!("Could not load languages: {e}")),
                        }
                    }
                }
                Reply::ResumeItems(generation, result) if generation == self.image_generation => {
                    self.resume.loading = false;
                    match result {
                        Ok(items) => {
                            let selected = self.resume.items.get(self.resume.index);
                            let index = selected
                                .and_then(|item| items.iter().position(|next| next.id == item.id))
                                .unwrap_or_else(|| {
                                    self.resume.index.min(items.len().saturating_sub(1))
                                });
                            self.resume.items = items;
                            self.resume.index = index;
                            self.resume.scroll.set(index as f32);
                        }
                        Err(_) => self.resume.failed = true,
                    }
                }
                // Ignore older library responses after a newer navigation request.
                Reply::Items(id, r) if id == self.request => {
                    self.busy = false;
                    match r {
                        Ok(items) => {
                            self.items = items;
                            if self.query.is_empty() && self.genre.is_none() && !self.favorite_only
                            {
                                self.visible = (0..self.items.len()).collect();
                                self.list_offset = 0;
                            } else {
                                self.rebuild();
                            }
                            self.restore_grid();
                        }
                        Err(e) => self.notify(e),
                    }
                }
                Reply::Items(..) | Reply::ResumeItems(..) => {}
                Reply::WarmLibrary(generation, key, result) => {
                    if generation == self.image_generation {
                        if let Ok(items) = result {
                            self.warm_libraries.insert(key, items.into());
                        }
                    }
                }
                Reply::Seasons(id, r) => {
                    if self.selected.as_ref().map(|x| &x.id) == Some(&id) {
                        if let Ok(items) = r {
                            self.seasons = items;
                        }
                    }
                }
                Reply::Episodes(id, r) => {
                    if self.selected.as_ref().map(|x| &x.id) == Some(&id) {
                        match r {
                            Ok(items) => self.episodes = items,
                            Err(e) => self.notify(e),
                        }
                    }
                }
                Reply::Trailer(id, r) => {
                    if self.page == Page::Detail
                        && self.selected.as_ref().map(|x| &x.id) == Some(&id)
                    {
                        if let Ok(items) = r {
                            if let Some(item) = items.first() {
                                if let Some(api) = &self.session {
                                    if let Ok(url) = api.stream(item) {
                                        if self.ensure_player(ctx) {
                                            let _ =
                                                self.player.as_mut().unwrap().load(&url, 0., true);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                Reply::Image(key, result) => {
                    uploaded = self.artwork.receive(ctx, key, result, self.clock);
                }
                Reply::Playlists(generation, Ok(items)) => {
                    if self.session.is_some() && self.image_generation == generation {
                        self.playlists = items;
                    }
                }
                Reply::Playlists(_, Err(_)) => {}
                Reply::ScrubPreview(generation, second, result) => {
                    self.scrub.pending = false;
                    if self.scrub.active && generation == self.scrub.generation {
                        if let Ok(image) = result {
                            self.scrub.preview = Some((
                                second,
                                ctx.load_texture("scrub-preview", image, TextureOptions::LINEAR),
                            ));
                        }
                    }
                }
                Reply::Flag(generation, item, flag, result) => {
                    if generation == self.image_generation && self.session.is_some() {
                        self.pending_flags.remove(&item.id);
                        match result {
                            Ok(()) => self.apply_item_flag(&item, flag),
                            Err(e) => self.notify(e),
                        }
                    }
                }
                Reply::Notice(Err(e)) => self.notify(e),
                Reply::Notice(Ok(())) => {}
            }
        }
        if uploaded || started.elapsed().as_millis() >= 3 {
            ctx.request_repaint();
        }
    }

    pub(super) fn logout(&mut self, ctx: &Context) {
        if jellyfin::SavedSession::forget().is_err() {
            self.notify("Could not remove saved session");
        }
        self.stop_video();
        self.request = self.request.wrapping_add(1);
        self.busy = false;
        self.pending_flags.clear();
        if let Some(api) = self.session.take() {
            self.job(ctx, async move { Reply::Notice(api.logout().await) });
        }
        self.items.clear();
        self.visible.clear();
        self.filter_cards.clear();
        self.filter_from_cards.clear();
        self.libraries.clear();
        self.languages.clear();
        self.resume.items.clear();
        self.resume.index = 0;
        self.resume.scroll.set(0.);
        self.resume.loading = false;
        self.resume.failed = false;
        self.resume.art = None;
        self.resume.art_previous = None;
        self.playlists.clear();
        self.image_generation += 1;
        self.warm_libraries.clear();
        self.warm_requested.clear();
        self.selected = None;
        self.library_history.clear();
        self.grid_key = None;
        self.grid_positions.clear();
        self.detail_selections.clear();
        self.artwork.clear();
        self.page = Page::Login;
        self.keyboard_state.visible = true;
    }
}

async fn load_libraries(api: JResult<Jellyfin>) -> JResult<(Jellyfin, Vec<Item>)> {
    let api = api?;
    let libraries = api.libraries().await?;
    Ok((api, libraries))
}

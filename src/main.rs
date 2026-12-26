#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod input;
mod jellyfin;
mod motion;
mod player;
use eframe::egui::{self, *};
use jellyfin::{Item, Jellyfin};
use motion::Spring;
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc,
    time::Instant,
};

const MENU_FONT_SIZE: f32 = 46.;
const MENU_ROW_HEIGHT: f32 = 65.;

fn load_grid_pan() -> bool {
    jellyfin::SavedSession::path()
        .ok()
        .and_then(|p| std::fs::read(p.with_file_name("grid-pan.json")).ok())
        .and_then(|bytes| serde_json::from_slice::<bool>(&bytes).ok())
        .unwrap_or(false)
}
fn save_grid_pan(value: bool) -> Result<(), String> {
    let path = jellyfin::SavedSession::path()?.with_file_name("grid-pan.json");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, if value { "true" } else { "false" }).map_err(|e| e.to_string())
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_title("aster · Jellyfin")
            .with_fullscreen(true),
        ..Default::default()
    };
    eframe::run_native(
        "aster",
        opts,
        Box::new(|cc| {
            input::install_native_phases();
            let mut app = App::new(&cc.egui_ctx);
            app.restore_session(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}
type JResult<T> = Result<T, String>;
enum Reply {
    Login(JResult<(Jellyfin, Vec<Item>)>),
    Items(u64, JResult<(Vec<Item>, Vec<usize>)>),
    WarmLibrary(u64, String, JResult<Vec<Item>>),
    Episodes(String, JResult<Vec<Item>>),
    Seasons(String, JResult<Vec<Item>>),
    Trailer(String, JResult<Vec<Item>>),
    Image(String, JResult<ColorImage>),
    Notice(JResult<()>),
    ScrubPreview(u64, i64, JResult<ColorImage>),
    Playlists(u64, JResult<Vec<Item>>),
}
enum ImageJob {
    Load(Jellyfin, String, String, String, u32, String),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Login,
    Menu,
    Grid,
    Detail,
    Overview,
    Filter,
    Settings,
    Developer,
    KeyboardTest,
    Playing,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    Search,
    Genres,
    Lists,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Server,
    Username,
    Password,
    Search,
    Test,
}
#[derive(Clone)]
enum Action {
    Menu(usize),
    Back,
    Filter,
    Detail(usize),
    Play(Item, bool),
    FilterTab(Filter),
    SearchResult(usize),
    Genre(String),
    FavoriteFilter,
    All,
    OpenList(Item),
    Field(Field),
    Key(String),
    Login,
    Logout,
    ToggleFull,
    Quit,
    Season(Option<i32>),
    Toggle,
    Relative(f64),
    Audio,
    Subtitle,
    LanguageMenu(bool),
    Developer,
    KeyboardTest,
    TrailerToggle,
    InvertGridPan,
    ReadMore,
    Zoom(f32),
    None,
}
type TrackPopup = (bool, usize, Vec<(String, String, bool)>);

struct App {
    page: Page,
    filter: Filter,
    filter_from: Page,
    field: Field,
    keyboard: bool,
    keyboard_slide: Spring,
    shift: bool,
    caps: bool,
    symbols: bool,
    caret: usize,
    keyboard_test: String,
    key_hold: Option<(String, f32)>,
    key_alternatives: Vec<String>,
    key_anchor: Option<Rect>,
    key_repeat: f32,
    server: String,
    username: String,
    password: String,
    query: String,
    session: Option<Jellyfin>,
    libraries: Vec<Item>,
    warm_libraries: HashMap<String, Vec<Item>>,
    warm_requested: HashSet<String>,
    forward_preview: Spring,
    forward_drag: bool,
    playlists: Vec<Item>,
    image_generation: u64,
    items: Vec<Item>,
    visible: Vec<usize>,
    filter_cards: Vec<(Item, Rect, f32)>,
    filter_from_cards: Vec<(Item, Rect, f32)>,
    filter_started: f32,
    stack: Vec<(Vec<Item>, String, Option<String>)>,
    grid_key: Option<String>,
    grid_positions: HashMap<String, (String, f32, f32)>,
    library_name: String,
    request: u64,
    busy: bool,
    selected: Option<Item>,
    episodes: Vec<Item>,
    seasons: Vec<Item>,
    preview: Option<TextureHandle>,
    preview_previous: Option<TextureHandle>,
    preview_since: f32,
    season: Option<i32>,
    browsing: bool,
    menu_index: usize,
    quit_open: bool,
    quit_index: usize,
    quit_slide: Spring,
    quit_scroll: Spring,
    quit_swipe: Option<f32>,
    detail_index: usize,
    list_offset: usize,
    favorite_only: bool,
    genre: Option<String>,
    expanded: bool,
    x: Spring,
    y: Spring,
    zoom: Spring,
    detail: Spring,
    overview: Spring,
    sheet: Spring,
    sheet_drag: bool,
    sheet_started_closed: bool,
    sheet_velocity: f32,
    trailer: Spring,
    gesture: input::Adapter,
    scroll_acc: f32,
    focus_pan: Vec2,
    pinch_latched: bool,
    grid_pinch_zoom: bool,
    grid_touch_pan: bool,
    back_preview: Spring,
    back_swipe: bool,
    local_back_latched: bool,
    settings_forward_swipe: Option<f32>,
    settings_back_swipe: Option<f32>,
    back_tracking: bool,
    back_release_velocity: f32,
    back_visual_swipe: bool,
    back_commit: Option<(bool, f32)>,
    outgoing_back: Option<(bool, f32)>,
    parent_scenes: Vec<(Page, Vec<epaint::ClippedShape>, Vec<TextureHandle>)>,
    page_scale: Spring,
    settings_slide: Spring,
    menu_scroll: Spring,
    settings_scroll: Spring,
    settings_selection: Option<Id>,
    language_menu: Option<bool>,
    language_add: bool,
    language_remove: bool,
    language_index: usize,
    language_focus: [usize; 2],
    language_scroll: Spring,
    language_parent_scroll: Spring,
    language_slide: Spring,
    language_child_slide: Spring,
    settings_y: Spring,
    language_y: Spring,
    language_child_y: Spring,
    language_exit_rows: Vec<String>,
    language_child_exit_rows: Vec<String>,
    language_exit_index: usize,
    language_child_exit_index: usize,
    language_child_exit_scroll: f32,
    language_hold: Option<f64>,
    language_drag: bool,
    language_delta: f32,
    language_priorities: [Vec<String>; 2],
    page_forward: bool,
    last_scene: Vec<epaint::ClippedShape>,
    outgoing_scene: Vec<epaint::ClippedShape>,
    outgoing_page: Page,
    last_scene_textures: Vec<TextureHandle>,
    outgoing_textures: Vec<TextureHandle>,
    playback_pan: Vec2,
    playback_axis: Option<bool>,
    player_focus: usize,
    track_popup: Option<TrackPopup>,
    volume_active: bool,
    scrub_active: bool,
    scrub_resume: bool,
    scrub_target: f64,
    scrub_generation: u64,
    scrub_pending: bool,
    scrub_requested: Option<i64>,
    scrub_preview: Option<(i64, TextureHandle)>,
    scrub_changed: f32,
    last: Instant,
    cursor_retry_at: Instant,
    cursor_focused: bool,
    clock: f32,
    title_marquee_started: f32,
    tx: mpsc::Sender<Reply>,
    rx: mpsc::Receiver<Reply>,
    image_tx: crossbeam_channel::Sender<ImageJob>,
    report_tx: mpsc::Sender<(Jellyfin, Item, &'static str, f64, bool)>,
    textures: HashMap<String, TextureHandle>,
    texture_used: HashMap<String, f32>,
    pending: HashSet<String>,
    failed: HashSet<String>,
    player: Option<player::Player>,
    playback_item: Option<Item>,
    from_player: Page,
    autoplay_trailer: bool,
    invert_grid_pan: bool,
    trailer_requested: bool,
    controls: Spring,
    last_touch: f32,
    report_at: f32,
    reported_start: bool,
    pending_open: Option<usize>,
    status: String,
    status_at: f32,
}
impl App {
    fn new(context: &Context) -> Self {
        let icon_context = context.clone();
        std::thread::spawn(move || {
            preload_player_icons(&icon_context);
            icon_context.request_repaint();
        });
        let (tx, rx) = mpsc::channel();
        let (image_tx, image_rx) = crossbeam_channel::unbounded();
        for _ in 0..4 {
            let tx = tx.clone();
            let rx = image_rx.clone();
            let ctx = context.clone();
            std::thread::spawn(move || {
                while let Ok(job) = rx.recv() {
                    let ImageJob::Load(api, key, id, kind, width, tag) = job;
                    let _ = tx.send(Reply::Image(
                        key,
                        api.image(&id, &kind, width, &tag).map(|img| {
                            ColorImage::from_rgba_unmultiplied(
                                [img.width() as usize, img.height() as usize],
                                img.as_raw(),
                            )
                        }),
                    ));
                    ctx.request_repaint();
                }
            });
        }
        let (report_tx, report_rx) = mpsc::channel::<(Jellyfin, Item, &'static str, f64, bool)>();
        {
            let tx = tx.clone();
            let context = context.clone();
            std::thread::spawn(move || {
                while let Ok((api, item, event, position, paused)) = report_rx.recv() {
                    let result = api.report(event, &item, position, paused);
                    let _ = tx.send(Reply::Notice(result));
                    context.request_repaint();
                }
            });
        }
        let mut visuals = Visuals::dark();
        visuals.panel_fill = Color32::BLACK;
        visuals.window_fill = Color32::BLACK;
        context.set_visuals(visuals);
        Self {
            page: Page::Login,
            filter: Filter::Search,
            filter_from: Page::Grid,
            field: Field::Server,
            keyboard: false,
            keyboard_slide: Spring::new(0.),
            shift: false,
            caps: false,
            symbols: false,
            caret: usize::MAX,
            keyboard_test: String::new(),
            key_hold: None,
            key_alternatives: Vec::new(),
            key_anchor: None,
            key_repeat: 0.,
            server: "http://".into(),
            username: String::new(),
            password: String::new(),
            query: String::new(),
            session: None,
            libraries: vec![],
            warm_libraries: HashMap::new(),
            warm_requested: HashSet::new(),
            forward_preview: Spring::new(0.),
            forward_drag: false,
            playlists: vec![],
            image_generation: 0,
            items: vec![],
            visible: vec![],
            filter_cards: vec![],
            filter_from_cards: vec![],
            filter_started: -10.,
            stack: vec![],
            grid_key: None,
            grid_positions: HashMap::new(),
            library_name: String::new(),
            request: 0,
            busy: false,
            selected: None,
            episodes: vec![],
            seasons: vec![],
            preview: None,
            preview_previous: None,
            preview_since: 0.,
            season: None,
            browsing: false,
            menu_index: 0,
            quit_open: false,
            quit_index: 1,
            quit_slide: Spring::new(0.),
            quit_scroll: Spring::new(1.),
            quit_swipe: None,
            detail_index: 0,
            list_offset: 0,
            favorite_only: false,
            genre: None,
            expanded: false,
            x: Spring::new(0.),
            y: Spring::new(0.),
            zoom: Spring::new(1.),
            detail: Spring::new(0.),
            overview: Spring::new(0.),
            sheet: Spring::new(0.),
            sheet_drag: false,
            sheet_started_closed: false,
            sheet_velocity: 0.,
            trailer: Spring::new(0.),
            gesture: Default::default(),
            scroll_acc: 0.,
            focus_pan: Vec2::ZERO,
            pinch_latched: false,
            grid_pinch_zoom: false,
            grid_touch_pan: false,
            back_preview: Spring::new(0.),
            back_swipe: false,
            local_back_latched: false,
            settings_forward_swipe: None,
            settings_back_swipe: None,
            back_tracking: false,
            back_release_velocity: 0.,
            back_visual_swipe: false,
            back_commit: None,
            outgoing_back: None,
            parent_scenes: Vec::new(),
            page_scale: Spring::new(1.),
            settings_slide: Spring::new(0.),
            menu_scroll: Spring::new(0.),
            settings_scroll: Spring::new(1.),
            settings_selection: None,
            language_menu: None,
            language_add: false,
            language_remove: false,
            language_index: 0,
            language_focus: [0; 2],
            language_scroll: Spring::new(0.),
            language_parent_scroll: Spring::new(0.),
            language_slide: Spring::new(0.),
            language_child_slide: Spring::new(0.),
            settings_y: Spring::new(1.),
            language_y: Spring::new(1.),
            language_child_y: Spring::new(1.),
            language_exit_rows: Vec::new(),
            language_child_exit_rows: Vec::new(),
            language_exit_index: 0,
            language_child_exit_index: 0,
            language_child_exit_scroll: 0.,
            language_hold: None,
            language_drag: false,
            language_delta: 0.,
            language_priorities: jellyfin::SavedSession::path()
                .ok()
                .and_then(|p| std::fs::read(p.with_file_name("language-priorities.json")).ok())
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default(),
            page_forward: true,
            last_scene: Vec::new(),
            outgoing_scene: Vec::new(),
            outgoing_page: Page::Login,
            last_scene_textures: Vec::new(),
            outgoing_textures: Vec::new(),
            playback_pan: Vec2::ZERO,
            playback_axis: None,
            player_focus: 2,
            track_popup: None,
            volume_active: false,
            scrub_active: false,
            scrub_resume: false,
            scrub_target: 0.,
            scrub_generation: 0,
            scrub_pending: false,
            scrub_requested: None,
            scrub_preview: None,
            scrub_changed: 0.,
            last: Instant::now(),
            cursor_retry_at: Instant::now(),
            cursor_focused: false,
            clock: 0.,
            title_marquee_started: 0.,
            tx,
            rx,
            image_tx,
            report_tx,
            textures: HashMap::new(),
            texture_used: HashMap::new(),
            pending: HashSet::new(),
            failed: HashSet::new(),
            player: None,
            playback_item: None,
            from_player: Page::Grid,
            autoplay_trailer: true,
            invert_grid_pan: load_grid_pan(),
            trailer_requested: false,
            controls: Spring::new(1.),
            last_touch: 0.,
            report_at: 0.,
            reported_start: false,
            pending_open: None,
            status: String::new(),
            status_at: 0.,
        }
    }
    fn notify(&mut self, s: impl Into<String>) {
        self.status = s.into();
        self.status_at = self.clock;
    }
    fn job(&self, ctx: &Context, f: impl FnOnce() -> Reply + Send + 'static) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
    }
    fn restore_session(&mut self, ctx: &Context) {
        if let Some(saved) = jellyfin::SavedSession::load() {
            self.server = saved.server.clone();
            self.username = saved.username.clone();
            self.busy = true;
            self.job(ctx, move || {
                Reply::Login(Jellyfin::restore(saved).and_then(|a| a.libraries().map(|l| (a, l))))
            });
        }
    }
    fn login(&mut self, ctx: &Context) {
        if self.busy {
            return;
        }
        self.busy = true;
        let s = self.server.clone();
        let u = self.username.clone();
        let p = self.password.clone();
        self.job(ctx, move || {
            Reply::Login(Jellyfin::connect(&s, &u, &p).and_then(|a| a.libraries().map(|l| (a, l))))
        });
    }
    fn remember_grid(&mut self) {
        if let Some(key) = self.grid_key.clone() {
            let i = motion::index(
                self.x.target.round() as i32,
                self.y.target.round() as i32,
                self.visible.len(),
            );
            if let Some(item) = self.visible.get(i).and_then(|j| self.items.get(*j)) {
                self.grid_positions
                    .insert(key, (item.id.clone(), self.x.target, self.y.target));
            }
        }
    }
    fn restore_grid(&mut self) {
        self.grid_touch_pan = false;
        self.x.set(0.);
        self.y.set(0.);
        self.zoom.set(1.);
        if let Some((id, x, y)) = self
            .grid_key
            .as_ref()
            .and_then(|key| self.grid_positions.get(key))
        {
            if let Some(i) = self.visible.iter().position(|j| self.items[*j].id == *id) {
                let (x, y) = motion::nearest(i, self.visible.len(), *x, *y);
                self.x.set(x);
                self.y.set(y);
            }
        }
    }
    fn request_items(
        &mut self,
        ctx: &Context,
        parent: Option<String>,
        types: String,
        label: String,
    ) {
        if let Some(api) = self.session.clone() {
            if matches!(self.page, Page::Grid | Page::Detail | Page::Filter) {
                self.remember_grid();
            }
            self.grid_key = parent.clone();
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
            if let Some(items) = parent
                .as_ref()
                .and_then(|key| self.warm_libraries.get(key))
                .cloned()
            {
                self.items = items;
                self.rebuild();
                self.restore_grid();
            }
            self.job(ctx, move || {
                Reply::Items(
                    id,
                    api.collection(parent.as_deref(), &types).map(|items| {
                        let visible = (0..items.len()).collect();
                        (items, visible)
                    }),
                )
            });
        }
    }
    fn rebuild(&mut self) {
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
    fn focus(&mut self, i: usize, open: bool) {
        if i >= self.visible.len() {
            return;
        }
        let (x, y) = motion::nearest(i, self.visible.len(), self.x.value, self.y.value);
        self.x.target = x;
        self.y.target = y;
        if open {
            self.pending_open = Some(i);
        }
    }
    fn open(&mut self, ctx: &Context, i: usize) {
        let Some(&j) = self.visible.get(i) else {
            return;
        };
        let item = self.items[j].clone();
        self.selected = Some(item.clone());
        self.title_marquee_started = self.clock;
        self.episodes.clear();
        self.seasons.clear();
        self.preview = None;
        self.preview_previous = None;
        self.browsing = false;
        self.expanded = false;
        self.detail_index = 0;
        self.season = None;
        self.page = Page::Detail;
        self.trailer_requested = false;
        if item.kind == "Series" {
            if let Some(api) = self.session.clone() {
                let id = item.id.clone();
                let season_api = api.clone();
                let season_id = id.clone();
                self.job(ctx, move || {
                    Reply::Seasons(season_id.clone(), season_api.seasons(&season_id))
                });
                self.job(ctx, move || Reply::Episodes(id.clone(), api.episodes(&id)));
            }
        }
    }
    fn load_trailer(&mut self, ctx: &Context) {
        if self.trailer_requested || !self.autoplay_trailer {
            return;
        }
        self.trailer_requested = true;
        if let (Some(api), Some(item)) = (self.session.clone(), self.selected.clone()) {
            if matches!(item.kind.as_str(), "Movie" | "Series") {
                let id = item.id;
                self.job(ctx, move || Reply::Trailer(id.clone(), api.trailers(&id)));
            }
        }
    }
    fn ensure_player(&mut self, ctx: &Context) -> bool {
        if self.player.is_none() {
            match player::Player::new(ctx) {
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
        jellyfin::SavedSession::path()
            .ok()
            .and_then(|p| std::fs::read(p.with_file_name("series-tracks.json")).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    fn remember_track(&self, subtitles: bool, language: String) -> Result<(), String> {
        let Some(key) = self.series_track_key(subtitles) else {
            return Ok(());
        };
        let mut preferences = Self::track_preferences();
        preferences.insert(key, language);
        let path = jellyfin::SavedSession::path()?.with_file_name("series-tracks.json");
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(
            path,
            serde_json::to_vec(&preferences).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())
    }
    fn restore_series_tracks(&self) {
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
                if p.restore_language(subtitles, language) {
                    break;
                }
            }
        }
    }
    fn begin_play(&mut self, ctx: &Context, item: Item, resume: bool) {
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
                self.scrub_active = false;
                self.scrub_resume = false;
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
    fn player_button_enabled(&self, index: usize) -> bool {
        match index {
            1 => self.adjacent_item(-1).is_some(),
            3 => self.adjacent_item(1).is_some(),
            _ => true,
        }
    }
    fn adjacent_episode(&mut self, ctx: &Context, direction: i32) {
        let Some(item) = self.adjacent_item(direction).cloned() else {
            return;
        };
        let from = self.from_player;
        self.exit_play(ctx);
        self.begin_play(ctx, item, false);
        self.from_player = from;
    }
    fn report(&self, _ctx: &Context, event: &'static str) {
        if let (Some(api), Some(item), Some(p)) = (
            self.session.clone(),
            self.playback_item.clone(),
            self.player.as_ref(),
        ) {
            let _ = self
                .report_tx
                .send((api, item, event, p.position, p.paused));
        }
    }
    fn stop_video(&mut self) {
        if let Some(p) = &mut self.player {
            p.stop();
        }
        self.trailer.target = 0.;
    }
    fn exit_play(&mut self, ctx: &Context) {
        if self.reported_start {
            self.report(ctx, "stop");
        }
        if let (Some(item), Some(p)) = (&self.playback_item, &self.player) {
            let id = item.id.clone();
            let ticks = (p.position * 10_000_000.) as i64;
            for x in self
                .items
                .iter_mut()
                .chain(self.episodes.iter_mut())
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
    fn finish_scrub(&mut self, commit: bool) {
        if !self.scrub_active {
            return;
        }
        self.scrub_active = false;
        self.scrub_generation = self.scrub_generation.wrapping_add(1);
        self.scrub_preview = None;
        if commit {
            if let Some(p) = &mut self.player {
                p.seek(self.scrub_target);
            }
        }
        if std::mem::take(&mut self.scrub_resume) {
            if let Some(p) = &mut self.player {
                if p.cmd(&["set", "pause", "no"]).is_ok() {
                    p.paused = false;
                }
            }
        }
        self.playback_pan = Vec2::ZERO;
    }
    fn back(&mut self, ctx: &Context) {
        if self.keyboard {
            self.keyboard = false;
            self.reset_keyboard();
            return;
        }
        if self.language_menu.is_some() {
            self.close_language_menu();
            return;
        }
        match self.page {
            Page::Playing => {
                if self.scrub_active {
                    self.finish_scrub(false);
                } else if self.volume_active {
                    self.volume_active = false;
                    self.playback_pan = Vec2::ZERO;
                } else if self.track_popup.take().is_some() {
                    self.playback_pan = Vec2::ZERO;
                } else {
                    self.exit_play(ctx);
                }
            }
            Page::Overview => {
                if self.browsing {
                    ctx.data_mut(|d| d.remove::<GestureFocus>(Id::new("gesture-focus")));
                    self.browsing = false;
                    self.season = None;
                } else {
                    self.page = Page::Detail;
                }
            }
            Page::Detail => {
                self.stop_video();
                self.page = Page::Grid;
            }
            Page::Filter => {
                self.keyboard = false;
                self.page = self.filter_from;
            }
            Page::Grid => {
                self.remember_grid();
                self.request += 1;
                self.busy = false;
                self.pending_open = None;
                if let Some((items, name, key)) = self.stack.pop() {
                    self.grid_key = key;
                    self.items = items;
                    self.library_name = name;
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
                self.keyboard = false;
                self.reset_keyboard();
                self.page = Page::Developer;
            }
            Page::Developer => self.page = Page::Settings,
            Page::Settings => self.page = Page::Menu,
            Page::Menu => {
                self.quit_open = !self.quit_open;
                if self.quit_open {
                    self.quit_index = 1;
                    self.quit_scroll.set(1.);
                }
            }
            Page::Login => {}
        }
    }
    fn warm_menu(&mut self, ctx: &Context) {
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
            self.job(ctx, move || {
                Reply::WarmLibrary(
                    generation,
                    lib_id.clone(),
                    api.collection(Some(&lib_id), ""),
                )
            });
        }
        if self.pending.len() >= 12 {
            return;
        }
        if let Some(items) = self.warm_libraries.get(&lib.id) {
            let center = self
                .grid_positions
                .get(&lib.id)
                .and_then(|(id, _, _)| items.iter().position(|item| &item.id == id))
                .unwrap_or(0);
            let batch: Vec<_> = (0..items.len().min(64))
                .map(|i| {
                    items[(center + items.len() + i - items.len().min(64) / 2) % items.len()]
                        .clone()
                })
                .collect();
            for item in batch {
                if self.pending.len() >= 12 {
                    break;
                }
                self.image(&item, "Primary");
            }
        }
    }
    fn image(&mut self, item: &Item, kind: &str) -> Option<TextureHandle> {
        if kind == "Primary"
            && !item.has_primary()
            && item.kind != "Episode"
            && item.kind != "Audio"
        {
            return None;
        }
        let (kind, width) = if kind == "Preview" {
            ("Primary", 1920)
        } else if kind == "Backdrop" {
            (kind, 1920)
        } else if kind == "Logo" {
            (kind, 640)
        } else {
            (kind, 320)
        };
        let tag = if kind == "Backdrop" {
            item.backdrop_image_tags.first()
        } else {
            item.image_tags.get(kind)
        }
        .cloned()
        .unwrap_or_default();
        let key = format!("{}:{}:{kind}:{width}:{tag}", self.image_generation, item.id);
        if let Some(t) = self.textures.get(&key) {
            self.texture_used.insert(key.clone(), self.clock);
            return Some(t.clone());
        }
        if self.pending.contains(&key) || self.failed.contains(&key) || self.pending.len() >= 48 {
            return None;
        }
        if let Some(api) = self.session.clone() {
            self.pending.insert(key.clone());
            let _ = self.image_tx.send(ImageJob::Load(
                api,
                key,
                item.id.clone(),
                kind.into(),
                width,
                tag,
            ));
        }
        None
    }
    fn replies(&mut self, ctx: &Context) {
        // Keep bursts of decoded artwork from monopolizing the UI frame.
        let started = Instant::now();
        let mut uploaded = false;
        while !uploaded && started.elapsed().as_millis() < 3 {
            let Ok(reply) = self.rx.try_recv() else { break };
            match reply {
                Reply::Login(r) => {
                    self.busy = false;
                    match r {
                        Ok((a, l)) => {
                            self.password.clear();
                            self.session = Some(a.clone());
                            self.libraries = l;
                            self.menu_index = 0;
                            let generation = self.image_generation;
                            self.job(ctx, move || {
                                Reply::Playlists(generation, a.collection(None, "Playlist"))
                            });
                            self.page = Page::Menu;
                            self.keyboard = false;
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
                Reply::Items(id, r) if id == self.request => {
                    self.busy = false;
                    match r {
                        Ok((items, visible)) => {
                            self.items = items;
                            if self.query.is_empty() && self.genre.is_none() && !self.favorite_only
                            {
                                self.visible = visible;
                                self.list_offset = 0;
                            } else {
                                self.rebuild();
                            }
                            self.restore_grid();
                        }
                        Err(e) => self.notify(e),
                    }
                }
                Reply::Items(..) => {}
                Reply::WarmLibrary(generation, key, result) => {
                    if generation == self.image_generation {
                        if let Ok(items) = result {
                            self.warm_libraries.insert(key, items);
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
                Reply::Image(key, r) => {
                    if !self.pending.remove(&key) {
                        continue;
                    }
                    match r {
                        Ok(img) => {
                            uploaded = true;
                            let color = img;
                            if self.textures.len() >= 640 {
                                if let Some(k) = self
                                    .texture_used
                                    .iter()
                                    .min_by(|a, b| a.1.total_cmp(b.1))
                                    .map(|(k, _)| k.clone())
                                {
                                    self.textures.remove(&k);
                                    self.texture_used.remove(&k);
                                }
                            }
                            self.texture_used.insert(key.clone(), self.clock);
                            self.textures.insert(
                                key.clone(),
                                ctx.load_texture(key, color, TextureOptions::LINEAR),
                            );
                        }
                        Err(_) => {
                            self.failed.insert(key);
                        }
                    }
                }
                Reply::Playlists(generation, Ok(items)) => {
                    if self.session.is_some() && self.image_generation == generation {
                        self.playlists = items;
                    }
                }
                Reply::Playlists(_, Err(_)) => {}
                Reply::ScrubPreview(generation, second, result) => {
                    self.scrub_pending = false;
                    if self.scrub_active && generation == self.scrub_generation {
                        if let Ok(image) = result {
                            self.scrub_preview = Some((
                                second,
                                ctx.load_texture("scrub-preview", image, TextureOptions::LINEAR),
                            ));
                        }
                    }
                }
                Reply::Notice(Err(e)) => self.notify(e),
                Reply::Notice(Ok(())) => {}
            }
        }
    }
    fn reset_keyboard(&mut self) {
        self.shift = false;
        self.caps = false;
        self.symbols = false;
        self.caret = usize::MAX;
        self.key_hold = None;
        self.key_alternatives.clear();
        self.key_anchor = None;
    }
    fn keyboard_text(&mut self, s: &str) {
        match s {
            "shift" => {
                self.shift = !self.shift;
                return;
            }
            "caps" => {
                self.caps = !self.caps;
                self.shift = false;
                return;
            }
            "symbols" => {
                self.symbols = !self.symbols;
                self.shift = false;
                return;
            }
            "done" | "close" => {
                self.keyboard = false;
                self.reset_keyboard();
                return;
            }
            _ => {}
        }
        let dest = match self.field {
            Field::Server => &mut self.server,
            Field::Username => &mut self.username,
            Field::Password => &mut self.password,
            Field::Search => &mut self.query,
            Field::Test => &mut self.keyboard_test,
        };
        let mut chars: Vec<char> = dest.chars().collect();
        let mut at = self.caret.min(chars.len());
        match s {
            "⌫" => {
                if at > 0 {
                    at -= 1;
                    chars.remove(at);
                }
            }
            "←" => at = at.saturating_sub(1),
            "→" => at = (at + 1).min(chars.len()),
            "clear" => {
                chars.clear();
                at = 0;
            }
            _ => {
                let value = if s == "space" { " " } else { s };
                chars.splice(at..at, value.chars());
                at += value.chars().count();
                self.shift = false;
            }
        }
        *dest = chars.into_iter().collect();
        self.caret = at;
        if self.field == Field::Search {
            self.rebuild();
        }
    }
    fn current_episode(&self) -> Option<Item> {
        self.episodes
            .iter()
            .find(|e| e.user_data.playback_position_ticks > 0 && !e.user_data.played)
            .or_else(|| self.episodes.iter().find(|e| !e.user_data.played))
            .or_else(|| self.episodes.first())
            .cloned()
    }
    fn detail_action(&mut self, ctx: &Context, i: usize) {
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
                self.stack.push((
                    self.items.clone(),
                    self.library_name.clone(),
                    self.grid_key.clone(),
                ));
                self.request_items(ctx, Some(item.id), String::new(), item.name);
            }
            0 | 1 => self.begin_play(ctx, item, i == 0),
            2 => {
                if let Some(api) = self.session.clone() {
                    let mut changed = item.clone();
                    changed.user_data.is_favorite = !changed.user_data.is_favorite;
                    self.update_item(changed);
                    self.job(ctx, move || Reply::Notice(api.favorite(&item)));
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
                    self.job(ctx, move || Reply::Notice(api.watched(&item)));
                }
            }
            _ => {}
        }
    }
    fn update_item(&mut self, changed: Item) {
        for i in self.items.iter_mut().chain(self.selected.iter_mut()) {
            if i.id == changed.id {
                *i = changed.clone();
            }
        }
    }
    fn action(&mut self, ctx: &Context, a: Action) {
        match a {
            Action::None => {}
            Action::Back => self.back(ctx),
            Action::Login => self.login(ctx),
            Action::Developer => {
                if cfg!(debug_assertions) {
                    self.page = Page::Developer;
                }
            }
            Action::KeyboardTest => {
                if cfg!(debug_assertions) {
                    self.page = Page::KeyboardTest;
                    self.field = Field::Test;
                    self.reset_keyboard();
                    self.keyboard = true;
                }
            }
            Action::Field(f) => {
                self.reset_keyboard();
                self.field = f;
                self.keyboard = true;
            }
            Action::Key(k) => self.keyboard_text(&k),
            Action::Menu(i) => {
                self.menu_index = i;
                if let Some(lib) = self.libraries.get(i).cloned() {
                    self.request_items(ctx, Some(lib.id), String::new(), lib.name.to_lowercase());
                } else if i == self.libraries.len() {
                    self.page = Page::Settings;
                }
            }
            Action::Detail(i) => self.detail_action(ctx, i),
            Action::Filter => {
                if self.page != Page::Filter {
                    self.filter_from = self.page;
                    self.page = Page::Filter;
                    self.filter = Filter::Search;
                    self.field = Field::Search;
                    self.keyboard = false;
                    self.list_offset = 0;
                } else {
                    self.back(ctx);
                }
            }
            Action::FilterTab(f) => {
                self.filter = f;
                self.list_offset = 0;
                self.keyboard = false;
            }
            Action::SearchResult(i) => {
                self.page = Page::Grid;
                self.keyboard = false;
                self.focus(i, true);
            }
            Action::Genre(g) => {
                self.genre = Some(g);
                self.query.clear();
                self.favorite_only = false;
                self.rebuild();
                self.page = Page::Grid;
            }
            Action::OpenList(item) => {
                self.stack.push((
                    self.items.clone(),
                    self.library_name.clone(),
                    self.grid_key.clone(),
                ));
                self.request_items(ctx, Some(item.id), String::new(), item.name);
            }
            Action::FavoriteFilter => {
                self.favorite_only = true;
                self.genre = None;
                self.query.clear();
                self.rebuild();
                self.page = Page::Grid;
            }
            Action::All => {
                self.favorite_only = false;
                self.genre = None;
                self.query.clear();
                self.rebuild();
                self.page = Page::Grid;
            }
            Action::Logout => {
                if jellyfin::SavedSession::forget().is_err() {
                    self.notify("Could not remove saved session");
                }
                self.stop_video();
                if let Some(api) = self.session.take() {
                    self.job(ctx, move || Reply::Notice(api.logout()));
                }
                self.items.clear();
                self.visible.clear();
                self.filter_cards.clear();
                self.filter_from_cards.clear();
                self.libraries.clear();
                self.playlists.clear();
                self.image_generation += 1;
                self.warm_libraries.clear();
                self.warm_requested.clear();
                self.pending.clear();
                self.selected = None;
                self.stack.clear();
                self.grid_key = None;
                self.grid_positions.clear();
                self.textures.clear();
                self.texture_used.clear();
                self.failed.clear();
                self.page = Page::Login;
                self.keyboard = true;
            }
            Action::ToggleFull => {
                let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
            }
            Action::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
            Action::LanguageMenu(sub) => {
                self.language_menu = Some(sub);
                self.language_index = self.language_focus[sub as usize];
                self.language_parent_scroll.set(self.language_index as f32);
                self.language_slide.set(0.);
            }
            Action::TrailerToggle => self.autoplay_trailer = !self.autoplay_trailer,
            Action::InvertGridPan => {
                self.invert_grid_pan = !self.invert_grid_pan;
                if let Err(e) = save_grid_pan(self.invert_grid_pan) {
                    self.notify(format!("Could not save grid preference: {e}"));
                }
            }
            Action::ReadMore => self.expanded = !self.expanded,
            Action::Season(s) => {
                ctx.data_mut(|d| d.remove::<GestureFocus>(Id::new("gesture-focus")));
                self.focus_pan = Vec2::ZERO;
                self.season = s;
                self.browsing = true;
                self.list_offset = 0;
            }
            Action::Play(i, r) => self.begin_play(ctx, i, r),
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
            Action::Zoom(z) => self.zoom.target = (self.zoom.target * z).clamp(0.32, 1.),
        }
    }
}
fn white(alpha: f32) -> Color32 {
    Color32::from_white_alpha((alpha.clamp(0., 1.) * 255.) as u8)
}
fn black(alpha: f32) -> Color32 {
    Color32::from_black_alpha((alpha.clamp(0., 1.) * 255.) as u8)
}
// Penpot shadow: offset (0, 0), blur 4, spread 2, white at 70%.
// Rasterize the existing egui glyph quads into one mask, not overlapping text draws.
type GlowCache = HashMap<(String, u32, u32), (TextureHandle, Rect, std::time::Instant)>;
const GLOW_CACHE_LIMIT: usize = 256;
type GlowPending = std::collections::HashSet<(String, u32, u32)>;
fn glow_pending_id() -> Id {
    Id::new("penpot-text-glow-pending")
}
fn glow_cache_id() -> Id {
    Id::new("penpot-text-glow-cache")
}
fn text_glow(
    p: &Painter,
    galley: &egui::Galley,
    text: &str,
    size: f32,
) -> Option<(TextureHandle, Rect, f32)> {
    let ctx = p.ctx();
    let scale = ctx.pixels_per_point();
    let key = (text.to_owned(), size.to_bits(), scale.to_bits());
    if let Some(hit) = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<GlowCache>(glow_cache_id())
            .get(&key)
            .cloned()
    }) {
        let (texture, rect, ready_at) = hit;
        let opacity = (ready_at.elapsed().as_secs_f32() / 0.16).clamp(0., 1.);
        if opacity < 1. {
            ctx.request_repaint();
        }
        return Some((texture, rect, opacity));
    }
    let bounds = galley.mesh_bounds;
    if !bounds.is_finite() || bounds.width() <= 0. || bounds.height() <= 0. {
        return None;
    }
    let pad = (10. * scale).ceil();
    let origin = pos2(
        (bounds.min.x * scale).floor() - pad,
        (bounds.min.y * scale).floor() - pad,
    );
    let w = ((bounds.max.x * scale).ceil() + pad - origin.x) as u32;
    let h = ((bounds.max.y * scale).ceil() + pad - origin.y) as u32;
    if w == 0 || h == 0 || w > 8192 || h > 2048 {
        return None;
    }
    // Never rasterize or blur on the frame thread. Bound concurrent jobs so
    // rapid navigation cannot flood the CPU with obsolete glow requests.
    let queued = ctx.data_mut(|d| {
        let pending = d.get_temp_mut_or_default::<GlowPending>(glow_pending_id());
        pending.len() < 2 && pending.insert(key.clone())
    });
    if !queued {
        return None;
    }
    let atlas = ctx.fonts(|f| f.image());
    let galley = galley.clone();
    let ctx = ctx.clone();
    let compact = text == "read more…" || text == "read less";
    std::thread::spawn(move || {
        let mut mask = image::GrayImage::new(w, h);
        for row in &galley.rows {
            for quad in row.visuals.mesh.vertices.as_chunks::<4>().0 {
                let mut lo = quad[0].pos;
                let mut hi = lo;
                let mut uv_lo = quad[0].uv;
                let mut uv_hi = uv_lo;
                for v in quad {
                    lo = lo.min(v.pos);
                    hi = hi.max(v.pos);
                    uv_lo = uv_lo.min(v.uv);
                    uv_hi = uv_hi.max(v.uv);
                }
                let lo = lo * scale - origin.to_vec2();
                let hi = hi * scale - origin.to_vec2();
                if hi.x <= lo.x || hi.y <= lo.y || uv_hi.x <= uv_lo.x || uv_hi.y <= uv_lo.y {
                    continue;
                }
                for y in (lo.y.floor().max(0.) as u32)..(hi.y.ceil().min(h as f32) as u32) {
                    for x in (lo.x.floor().max(0.) as u32)..(hi.x.ceil().min(w as f32) as u32) {
                        let u = (uv_lo.x
                            + (uv_hi.x - uv_lo.x)
                                * ((x as f32 + 0.5 - lo.x) / (hi.x - lo.x)).clamp(0., 0.99999))
                            as usize;
                        let v = (uv_lo.y
                            + (uv_hi.y - uv_lo.y)
                                * ((y as f32 + 0.5 - lo.y) / (hi.y - lo.y)).clamp(0., 0.99999))
                            as usize;
                        if u < atlas.size[0] && v < atlas.size[1] {
                            let coverage = (atlas.pixels[v * atlas.size[0] + u].clamp(0., 1.)
                                * 255.)
                                .round() as u8;
                            let dst = mask.get_pixel_mut(x, y);
                            dst.0[0] = dst.0[0].max(coverage);
                        }
                    }
                }
            }
        }
        let spread_radius: f32 = if compact { 0.5 } else { 2. };
        let radius = (spread_radius * scale).ceil() as i32;
        let mut spread = image::GrayImage::new(w, h);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let mut coverage = 0;
                for dy in -radius..=radius {
                    for dx in -radius..=radius {
                        if (dx * dx + dy * dy) as f32 > (spread_radius * scale).powi(2) {
                            continue;
                        }
                        let (sx, sy) = (x + dx, y + dy);
                        if sx >= 0 && sy >= 0 && sx < w as i32 && sy < h as i32 {
                            coverage = coverage.max(mask.get_pixel(sx as u32, sy as u32).0[0]);
                        }
                    }
                }
                spread.put_pixel(x as u32, y as u32, image::Luma([coverage]));
            }
        }
        // CSS/Penpot blur radius 4 corresponds to Gaussian sigma 2.
        let blurred =
            image::imageops::blur(&spread, if compact { 1.2 * scale } else { 2. * scale });
        let pixels = blurred
            .pixels()
            .map(|px| {
                Color32::from_white_alpha(
                    (px.0[0] as f32 * if compact { 0.35 } else { 0.7 }).round() as u8,
                )
            })
            .collect();
        let texture = ctx.load_texture(
            "penpot-text-glow",
            ColorImage {
                size: [w as usize, h as usize],
                pixels,
            },
            TextureOptions::LINEAR,
        );
        let rect = Rect::from_min_size(origin / scale, vec2(w as f32, h as f32) / scale);
        ctx.data_mut(|d| {
            let cache = d.get_temp_mut_or_default::<GlowCache>(glow_cache_id());
            if cache.len() >= GLOW_CACHE_LIMIT {
                if let Some(old) = cache.keys().next().cloned() {
                    cache.remove(&old);
                }
            }
            cache.insert(key.clone(), (texture, rect, std::time::Instant::now()));
            d.get_temp_mut_or_default::<GlowPending>(glow_pending_id())
                .remove(&key);
        });
        ctx.request_repaint();
    });
    None
}
// Animate opacity only; the cached blur geometry remains unchanged.
fn focus_glow(p: &Painter, id: Id, focused: bool) -> f32 {
    let ctx = p.ctx();
    let time = ctx.input(|i| i.time);
    let (started, stopped) = ctx.data_mut(|d| {
        let state = d
            .get_temp_mut_or_insert_with::<(f64, Option<f64>)>(id.with("pulse-phase"), || {
                (time, Some(time))
            });
        if focused && state.1.is_some() {
            *state = (time, None);
        } else if !focused && state.1.is_none() {
            state.1 = Some(time);
        }
        *state
    });
    let elapsed = (stopped.unwrap_or(time) - started).max(0.);
    let phase = elapsed * std::f64::consts::TAU / 2.4;
    let pulse = 0.5 + 0.5 * phase.cos() as f32;
    let fade = stopped.map_or(1., |end| (1. - (time - end) / 0.16).clamp(0., 1.) as f32);
    if focused || fade > 0. {
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
    pulse * fade
}
fn label(p: &Painter, pos: Pos2, text: &str, size: f32, alpha: f32, glow: bool) {
    label_with_id(
        p,
        pos,
        text,
        size,
        alpha,
        glow,
        Id::new(("label-glow", text, size.round() as i32)),
    );
}
fn label_with_id(p: &Painter, pos: Pos2, text: &str, size: f32, alpha: f32, glow: bool, id: Id) {
    label_with_glow_mode(p, pos, text, size, alpha, glow, id, true);
}
#[allow(clippy::too_many_arguments)]
fn label_with_glow_mode(
    p: &Painter,
    pos: Pos2,
    text: &str,
    size: f32,
    alpha: f32,
    glow: bool,
    id: Id,
    pulse: bool,
) {
    let halo = if pulse {
        focus_glow(p, id, glow)
    } else {
        p.ctx().animate_bool_with_time(id, glow, 0.16)
    };
    let galley = p.layout_no_wrap(
        text.to_owned(),
        FontId::proportional(size),
        white(alpha * if glow { 1. } else { 0.92 }),
    );
    let anchor = Align2::LEFT_CENTER.anchor_size(pos, galley.size()).min;
    if glow || halo > 0.001 {
        // Request the glow texture even when the pulse reaches zero.
        // Use the very same glyph mesh and origin as the foreground.
        if let Some((texture, rect, ready_alpha)) = text_glow(p, &galley, text, size) {
            p.image(
                texture.id(),
                rect.translate(anchor.to_vec2()),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                white(alpha * halo * if pulse { 1. } else { ready_alpha }),
            );
        }
    }
    p.galley(anchor, galley, white(alpha * if glow { 1. } else { 0.92 }));
}
// Player controls use a quieter focus halo than the main navigation.
fn player_focus_label(p: &Painter, pos: Pos2, text: &str, size: f32, alpha: f32, focused: bool) {
    let color = white(alpha * if focused { 1. } else { 0.72 });
    let galley = p.layout_no_wrap(text.to_owned(), FontId::proportional(size), color);
    let anchor = Align2::LEFT_CENTER.anchor_size(pos, galley.size()).min;
    let halo = focus_glow(p, Id::new(("player-label-glow", text)), focused);
    if focused || halo > 0.001 {
        if let Some((texture, rect, _)) = text_glow(p, &galley, text, size) {
            p.image(
                texture.id(),
                rect.translate(anchor.to_vec2()),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                white(alpha * 0.25 * halo),
            );
        }
    }
    p.galley(anchor, galley, color);
}
// Paint the caret independently of the text layout, at the galley's actual cursor.
fn input_text(p: &Painter, pos: Pos2, text: &str, size: f32, alpha: f32, caret: Option<usize>) {
    let color = white(alpha);
    let galley = p.layout_no_wrap(text.to_owned(), FontId::proportional(size), color);
    let mut origin = Align2::LEFT_CENTER.anchor_size(pos, galley.size()).min;
    if let Some(index) = caret {
        let cursor = galley.pos_from_cursor(
            &galley.from_ccursor(egui::text::CCursor::new(index.min(text.chars().count()))),
        );
        let right = p.clip_rect().right() - 3.;
        origin.x -= (origin.x + cursor.min.x - right).max(0.);
        let x = origin.x + cursor.min.x;
        p.line_segment(
            [pos2(x, pos.y - size * 0.48), pos2(x, pos.y + size * 0.48)],
            Stroke::new(1.5_f32, color),
        );
    }
    p.galley(origin, galley, color);
}
fn centered(p: &Painter, r: Rect, text: &str, size: f32, color: Color32) {
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(size),
        color,
    );
}
#[derive(Clone, Default)]
struct GestureFocus {
    targets: Vec<(Id, Rect)>,
    keyboard_point: Option<Pos2>,
    selected: Option<Id>,
    activate: bool,
    enabled: bool,
}
struct GestureHit {
    focused: bool,
    activated: bool,
}
impl GestureHit {
    fn hovered(&self) -> bool {
        self.focused
    }
    fn clicked(&self) -> bool {
        self.activated
    }
}
fn hit(ui: &mut Ui, r: Rect, id: impl std::hash::Hash) -> GestureHit {
    let id = ui.id().with(id);
    let key = Id::new("gesture-focus");
    let result = ui.ctx().data_mut(|d| {
        let mut f = d.get_temp::<GestureFocus>(key).unwrap_or_default();
        if f.enabled {
            f.targets.push((id, r));
            if f.selected.is_none() {
                f.selected = Some(id);
            }
        }
        let focused = f.enabled && f.selected == Some(id);
        let activated = focused && f.activate;
        if activated {
            f.activate = false;
        }
        d.insert_temp(key, f);
        GestureHit { focused, activated }
    });
    result
}
#[allow(clippy::too_many_arguments)]
fn row(
    ui: &mut Ui,
    p: &Painter,
    r: Rect,
    text: &str,
    size: f32,
    focused: bool,
    id: impl std::hash::Hash,
    alpha: f32,
) -> bool {
    let glow_id = ui.id().with(&id).with("row-glow");
    let response = hit(ui, r, id);
    label_with_id(
        p,
        r.left_center(),
        text,
        size,
        alpha
            * (if focused || response.hovered() {
                1.
            } else {
                0.78
            }),
        focused || response.hovered(),
        glow_id,
    );
    response.clicked()
}
fn button(
    ui: &mut Ui,
    p: &Painter,
    r: Rect,
    text: &str,
    id: impl std::hash::Hash,
    size: f32,
) -> bool {
    let response = hit(ui, r, id);
    let hover = response.hovered();
    p.rect_filled(r, 6., white(if hover { 0.16 } else { 0.06 }));
    p.rect_stroke(r, 6., Stroke::new(1.0_f32, white(0.23)), StrokeKind::Inside);
    if hover {
        let galley = p.layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::WHITE);
        label(
            p,
            r.center() - vec2(galley.size().x * 0.5, 0.),
            text,
            size,
            1.,
            true,
        );
    } else {
        centered(p, r, text, size, white(0.85));
    }
    response.clicked()
}
// Keyboard focus uses contrast rather than the navigation text halo.
fn keyboard_key(
    ui: &mut Ui,
    p: &Painter,
    r: Rect,
    text: &str,
    id: impl std::hash::Hash,
    s: f32,
    accent: bool,
) -> bool {
    let response = hit(ui, r, id);
    let focused = response.hovered();
    let fill = if focused {
        Color32::from_gray(230)
    } else if accent {
        Color32::from_gray(65)
    } else {
        Color32::from_rgb(30, 30, 34)
    };
    p.rect_filled(r, 9. * s, fill);
    centered(
        p,
        r,
        text,
        if text.chars().count() > 1 {
            15. * s
        } else {
            23. * s
        },
        if focused {
            Color32::from_gray(18)
        } else {
            Color32::from_gray(225)
        },
    );
    response.clicked()
}
fn gradient(p: &Painter, r: Rect, left: Color32, right: Color32, horizontal: bool) {
    let mut m = epaint::Mesh::default();
    let c = if horizontal {
        [left, right, right, left]
    } else {
        [left, left, right, right]
    };
    for (pos, col) in [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
    .into_iter()
    .zip(c)
    {
        m.vertices.push(epaint::Vertex {
            pos,
            uv: epaint::WHITE_UV,
            color: col,
        });
    }
    m.indices.extend([0, 1, 2, 0, 2, 3]);
    p.add(Shape::mesh(m));
}
fn tex_cover(p: &Painter, r: Rect, t: &TextureHandle, alpha: f32) {
    let sz = t.size_vec2();
    let ar = sz.x / sz.y.max(1.);
    let target = r.width() / r.height().max(1.);
    let uv = if ar > target {
        let w = target / ar;
        Rect::from_min_max(pos2((1. - w) * 0.5, 0.), pos2((1. + w) * 0.5, 1.))
    } else {
        let h = ar / target;
        Rect::from_min_max(pos2(0., (1. - h) * 0.5), pos2(1., (1. + h) * 0.5))
    };
    p.image(t.id(), r, uv, white(alpha));
}
fn tex_fit(p: &Painter, r: Rect, t: &TextureHandle, alpha: f32) {
    let size = t.size_vec2();
    let scale = (r.width() / size.x.max(1.)).min(r.height() / size.y.max(1.));
    p.image(
        t.id(),
        Rect::from_center_size(r.center(), size * scale),
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        white(alpha),
    );
}
fn clock_time(t: f64) -> String {
    let t = t.max(0.) as u64;
    if t >= 3600 {
        format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{:02}:{:02}", t / 60, t % 60)
    }
}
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
    fn controls_input(&mut self, ctx: &Context, dt: f32) {
        let g = self
            .gesture
            .read(ctx, dt, matches!(self.page, Page::Detail | Page::Grid));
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
        let mut edge_scroll = 0;
        let key = Id::new("gesture-focus");
        ctx.data_mut(|d| {
            let mut f = d.get_temp::<GestureFocus>(key).unwrap_or_default();
            f.enabled = generic;
            f.activate = generic && enter;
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
                                    self.job(ctx, move || Reply::Notice(api.favorite(&item)));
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
    fn start_page_transition(&mut self, from: Page) {
        fn depth(page: Page) -> i32 {
            match page {
                Page::Login => 0,
                Page::Menu => 1,
                Page::Grid | Page::Settings => 2,
                Page::Detail | Page::Filter | Page::Developer => 3,
                Page::KeyboardTest => 4,
                Page::Overview => 4,
                Page::Playing => 5,
            }
        }
        self.outgoing_back = self.back_commit.take();
        if matches!(
            (from, self.page),
            (Page::Menu, Page::Settings) | (Page::Settings, Page::Menu)
        ) {
            self.page_scale.set(1.);
            self.outgoing_scene.clear();
            self.outgoing_textures.clear();
            self.outgoing_back = None;
            return;
        }
        let forward = depth(self.page) > depth(from);
        if forward {
            self.parent_scenes.push((
                from,
                self.last_scene.clone(),
                self.last_scene_textures.clone(),
            ));
            if self.parent_scenes.len() > 8 {
                self.parent_scenes.remove(0);
            }
        } else if let Some(i) = self
            .parent_scenes
            .iter()
            .rposition(|(page, _, _)| *page == self.page)
        {
            self.parent_scenes.truncate(i);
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
                    self.overview.velocity = -self.back_release_velocity;
                }
            }
            self.outgoing_back = None;
            self.page_scale.set(1.);
            self.outgoing_scene.clear();
            self.outgoing_textures.clear();
            return;
        }
        self.page_forward = depth(self.page) > depth(from);
        self.outgoing_page = from;
        self.outgoing_scene = std::mem::take(&mut self.last_scene);
        self.outgoing_textures = std::mem::take(&mut self.last_scene_textures);
        self.page_scale
            .set(self.outgoing_back.map_or(0., |(_, start)| start));
        self.page_scale.target = 1.;
        if self.outgoing_back.is_some() {
            self.page_scale.velocity = self.back_release_velocity;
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
                    ctx,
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
                || self.scrub_active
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
                self.report(ctx, "start");
            }
            if loaded && self.clock - self.report_at > 10. {
                self.report_at = self.clock;
                self.report(ctx, "progress");
            }
            if self.player.as_ref().is_some_and(|p| p.ended) {
                let error = self.player.as_mut().and_then(|p| p.error.take());
                self.exit_play(ctx);
                if let Some(e) = error {
                    self.notify(e);
                }
            }
        }
        if !self.sheet_drag {
            self.sheet.update(dt, 18.);
        }
        for (s, r) in [
            (&mut self.x, 16.),
            (&mut self.y, 16.),
            (&mut self.zoom, 13.),
            (&mut self.detail, 10.),
            (&mut self.overview, 9.),
            (&mut self.trailer, 3.),
            (&mut self.controls, 10.),
        ] {
            s.update(dt, r);
        }
    }
    fn constellation(&self, p: &Painter, r: Rect, scale: f32) {
        p.rect_filled(r, 0., Color32::BLACK);
        let mut points = Vec::new();
        for n in 0..76 {
            let n = n as f32;
            let x = (n * 0.6180339).fract() + 0.017 * (self.clock * 0.21 + n).sin();
            let y = (n * 0.41421356).fract() + 0.022 * (self.clock * 0.14 + n * 1.7).cos();
            points.push(r.min + vec2(x * r.width(), y * r.height()));
        }
        let limit = r.height() * 0.22;
        for i in 0..points.len() {
            for j in i + 1..points.len() {
                let d = points[i].distance(points[j]);
                if d < limit {
                    p.line_segment(
                        [points[i], points[j]],
                        Stroke::new(scale, white(0.14 * (1. - d / limit))),
                    );
                }
            }
            p.circle_filled(points[i], 1.7 * scale, white(0.28));
        }
        gradient(p, r, black(0.30), black(0.), true);
    }
    fn paint_live_background(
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
            );
        }
    }
    fn menu_with_slide(&mut self, _ui: &mut Ui, p: &Painter, r: Rect, s: f32, t: f32) -> Action {
        let a = Action::None;
        let mut labels: Vec<String> = self
            .libraries
            .iter()
            .map(|x| x.name.to_lowercase())
            .collect();
        labels.push("settings".into());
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
    fn poster(&mut self, p: &Painter, r: Rect, item: &Item, alpha: f32) {
        if let Some(t) = self.image(item, "Primary") {
            tex_cover(p, r, &t, alpha);
        } else {
            // Original, non-art placeholder; actual posters are loaded from Jellyfin.
            let seed = item
                .id
                .bytes()
                .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
            let color = Color32::from_rgb(
                28 + (seed % 38) as u8,
                29 + ((seed >> 8) % 30) as u8,
                40 + ((seed >> 16) % 31) as u8,
            );
            p.rect_filled(r, 1., color.gamma_multiply(alpha));
            gradient(p, r, black(0.), black(0.75), false);
            let clipped = p.with_clip_rect(r.shrink(5.));
            let g = clipped.layout(
                item.name.clone(),
                FontId::proportional((r.width() * 0.12).clamp(8., 22.)),
                white(alpha),
                r.width() - 12.,
            );
            clipped.galley(
                r.left_bottom() - vec2(-6., g.size().y + 8.),
                g,
                white(alpha),
            );
        }
    }
    fn detail_layout(
        &self,
        p: &Painter,
        r: Rect,
        s: f32,
        item: &Item,
    ) -> (Vec2, f32, f32, Vec<String>) {
        let labels: Vec<String> = if item.container() {
            vec![
                if item.kind == "Series" {
                    if self
                        .current_episode()
                        .is_some_and(|e| e.user_data.playback_position_ticks > 0)
                    {
                        "continue watching".into()
                    } else {
                        "start watching".into()
                    }
                } else {
                    "browse items".into()
                },
                if item.kind == "Series" {
                    "play episode from beginning".into()
                } else {
                    "browse collection".into()
                },
                if item.user_data.is_favorite {
                    "remove from favorites".into()
                } else {
                    "add to favorites".into()
                },
                "more info".into(),
                if item.user_data.played {
                    "mark unwatched".into()
                } else {
                    "mark watched".into()
                },
            ]
        } else {
            vec![
                (if item.user_data.playback_position_ticks > 0 {
                    "continue watching"
                } else {
                    "play"
                })
                .into(),
                "play from beginning".into(),
                if item.user_data.is_favorite {
                    "remove from favorites".into()
                } else {
                    "add to favorites".into()
                },
                "more info".into(),
                if item.user_data.played {
                    "mark unwatched".into()
                } else {
                    "mark watched".into()
                },
            ]
        };
        let z = self.zoom.value.clamp(0.85, 1.25);
        let poster = vec2(203., 301.) * s * z;
        let font = s.min(poster.y / 340.);
        let measure = |text: &str, size: f32| {
            p.layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::WHITE)
                .size()
                .x
        };
        let menu_width = labels
            .iter()
            .enumerate()
            .map(|(i, text)| measure(text, 23. * font) + if i == 0 { 32. * font } else { 0. })
            .fold(0., f32::max);
        let desired = measure(&item.name, 44. * font)
            .max(menu_width)
            .max(measure(&item.metadata(), 20. * font));
        let available = (r.width() - poster.x - 72. * s)
            .min(480. * s)
            .min(r.width() * 0.60)
            .max(1.);
        let width = desired.min(available).max(menu_width.min(available));
        (poster, width, font, labels)
    }
    fn detail_shift(&self, p: &Painter, r: Rect, s: f32) -> f32 {
        self.selected.as_ref().map_or(0., |item| {
            let (_, width, _, _) = self.detail_layout(p, r, s, item);
            -(width + 24. * s) * 0.5 * self.detail.value.clamp(0., 1.)
        })
    }
    fn grid(&mut self, _ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        p.rect_filled(r, 0., Color32::BLACK);
        let n = self.visible.len();
        let transition = ((self.clock - self.filter_started) / 0.35).clamp(0., 1.);
        let blend = transition * transition * (3. - 2. * transition);
        if n == 0 && transition >= 1. {
            self.filter_cards.clear();
            centered(
                p,
                r,
                if self.busy {
                    "loading library…"
                } else {
                    "nothing to show"
                },
                28. * s,
                white(0.7),
            );
            return Action::None;
        }
        let z = self.zoom.value.clamp(0.32, 1.8);
        let pitch = vec2(142. * s, 210. * s) * z;
        let tile = pitch - vec2(7., 7.) * s * z;
        let center = r.center() + vec2(self.detail_shift(p, r, s), 0.);
        let cx = self.x.value;
        let cy = self.y.value;
        let nx = (r.width() / pitch.x * 0.5).ceil() as i32 + 3;
        let ny = (r.height() / pitch.y * 0.5).ceil() as i32 + 2;
        let mut cards = Vec::new();
        if n > 0 {
            for y in cy.round() as i32 - ny..=cy.round() as i32 + ny {
                for x in cx.round() as i32 - nx..=cx.round() as i32 + nx {
                    let dist = vec2(x as f32 - cx, y as f32 - cy).length();
                    let lift = (-dist * dist * 2.7).exp() * ((z - 0.32) / 0.68).clamp(0., 1.);
                    let pos = center + vec2((x as f32 - cx) * pitch.x, (y as f32 - cy) * pitch.y);
                    let rr = Rect::from_center_size(pos, tile * (1. + lift * 0.48));
                    if rr.intersects(r) {
                        cards.push((dist, rr, x, y, lift, motion::index(x, y, n)));
                    }
                }
            }
        }
        cards.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, _, _, _, _, index) in &cards {
            let item = self.items[self.visible[*index]].clone();
            let _ = self.image(&item, "Primary");
        }
        cards.reverse();
        let action = Action::None;
        let mut rendered = Vec::new();
        let mut previous = if transition < 1. {
            self.filter_from_cards.clone()
        } else {
            Vec::new()
        };
        for (_, mut rr, x, y, lift, index) in cards {
            if (self.detail.value > 0.001 || self.page == Page::Detail)
                && self.selected.is_some()
                && x == cx.round() as i32
                && y == cy.round() as i32
            {
                continue;
            }
            let item = self.items[self.visible[index]].clone();
            let mut opacity = 1.;
            if transition < 1. {
                let nearest = previous
                    .iter()
                    .enumerate()
                    .filter(|(_, (old, _, _))| old.id == item.id)
                    .min_by(|(_, a), (_, b)| {
                        a.1.center()
                            .distance_sq(rr.center())
                            .total_cmp(&b.1.center().distance_sq(rr.center()))
                    })
                    .map(|(i, _)| i);
                if let Some(i) = nearest {
                    let (_, old, alpha) = previous.swap_remove(i);
                    rr = Rect::from_min_max(
                        old.min.lerp(rr.min, blend),
                        old.max.lerp(rr.max, blend),
                    );
                    opacity = alpha + (1. - alpha) * blend;
                } else {
                    opacity = blend;
                }
            }
            rendered.push((item.clone(), rr, opacity));
            if lift > 0.1 {
                let shadow = epaint::Shadow {
                    offset: [0, (5. * s * lift).round().clamp(0., 127.) as i8],
                    blur: (24. * s * lift).round().clamp(1., 255.) as u8,
                    spread: 0,
                    color: black(0.75 * lift * opacity),
                };
                p.add(shadow.as_shape(rr, 0.));
            }
            self.poster(
                p,
                rr,
                &item,
                (0.65 + 0.35 * lift) * (1. - self.detail.value * 0.35) * opacity,
            );
        }
        for (item, rect, alpha) in previous {
            let alpha = alpha * (1. - blend);
            self.poster(p, rect, &item, alpha * 0.65);
            rendered.push((item, rect, alpha));
        }
        self.filter_cards = rendered;
        if transition >= 1. {
            self.filter_from_cards.clear();
        }
        if self.detail.value > 0.001 || self.page == Page::Detail {
            p.rect_filled(r, 0., black(self.detail.value * 0.48));
        }
        action
    }
    fn detail_panel(&mut self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        let Some(item) = self.selected.clone() else {
            return Action::None;
        };
        // Warm the more-info artwork only once the detail panel is open.
        if self.page == Page::Detail && self.pending.len() < 12 {
            let _ = self.image(&item, "Backdrop");
            let _ = self.image(&item, "Logo");
            if item.kind == "Series" {
                if let Some(episode) = self.current_episode() {
                    let kind = if episode.backdrop_image_tags.is_empty() {
                        "Preview"
                    } else {
                        "Backdrop"
                    };
                    let _ = self.image(&episode, kind);
                }
            }
        }
        let t = self.detail.value.clamp(0., 1.);
        if let Some(tex) = self.player.as_ref().and_then(|p| p.texture.clone()) {
            if self.page == Page::Detail && self.trailer.value > 0.015 {
                tex_cover(p, r, &tex, self.trailer.value);
                p.rect_filled(r, 0., black(self.trailer.value * 0.25));
            }
        }
        let z = self.zoom.value.clamp(0.32, 1.8);
        let tile = vec2(135., 203.) * s * z;
        let dx = self.x.value.round() - self.x.value;
        let dy = self.y.value.round() - self.y.value;
        let lift = (-(dx * dx + dy * dy) * 2.7).exp() * ((z - 0.32) / 0.68).clamp(0., 1.);
        let origin = r.center() + vec2(dx * 142., dy * 210.) * s * z;
        let (final_size, width, font, labels) = self.detail_layout(p, r, s, &item);
        let destination = r.center() - vec2((width + 24. * s) * 0.5, 0.);
        let size = tile * (1. + lift * 0.48);
        let card = Rect::from_center_size(
            origin + (destination - origin) * t,
            size + (final_size - size) * t,
        );
        let panel = Rect::from_min_size(
            card.right_top() + vec2(24. * s, 0.),
            vec2(width, card.height()),
        );
        let backdrop = Rect::from_min_max(
            card.left_top(),
            pos2(panel.right() + 24. * s, card.bottom()),
        );
        gradient(p, backdrop, black(0.92 * t), black(0.), true);
        self.poster(p, card, &item, 1.);
        let clip = p.with_clip_rect(panel.intersect(r));
        let poster_painter = p;
        let p = &clip;
        // Keep glyph metrics fixed while the poster and panel animate.
        let s = font;
        let galley = clip.layout_no_wrap(
            item.name.replace(['\n', '\r'], " "),
            FontId::proportional(44. * s),
            Color32::WHITE,
        );
        let title_height = galley.size().y;
        let padding = 12. * s;
        let title_rect = Rect::from_min_size(
            panel.min + vec2(0., padding),
            vec2(panel.width(), title_height),
        );
        let overflow = (galley.size().x - title_rect.width()).max(0.);
        let travel = overflow / (65. * s).max(1.);
        let pause = 1.4;
        let elapsed = (self.clock - self.title_marquee_started - 0.35).max(0.);
        let phase = elapsed % (2. * (pause + travel));
        let offset = if phase < pause {
            0.
        } else if phase < pause + travel {
            (phase - pause) / travel.max(0.001) * overflow
        } else if phase < 2. * pause + travel {
            overflow
        } else {
            (1. - (phase - 2. * pause - travel) / travel.max(0.001)) * overflow
        }
        .clamp(0., overflow);
        let title_painter = clip.with_clip_rect(title_rect.intersect(clip.clip_rect()));
        let fade = (28. * s).min(title_rect.width() * 0.25).max(1.);
        let left_strength = (offset / fade).clamp(0., 1.);
        let right_strength = ((overflow - offset) / fade).clamp(0., 1.);
        // Use the text renderer: galley row meshes contain font-atlas texel UVs,
        // not the normalized UVs expected by ordinary Shape::mesh rendering.
        let title_pos = title_rect.min - vec2(offset, 0.);
        let left_edge = title_rect.left() + if left_strength > 0. { fade } else { 0. };
        let right_edge = title_rect.right() - if right_strength > 0. { fade } else { 0. };
        let draw_strip = |x0: f32, x1: f32, alpha: f32| {
            if x1 <= x0 {
                return;
            }
            let strip =
                Rect::from_min_max(pos2(x0, title_rect.top()), pos2(x1, title_rect.bottom()));
            let clipped = title_painter.with_clip_rect(strip.intersect(title_painter.clip_rect()));
            clipped.galley_with_override_text_color(title_pos, galley.clone(), white(t * alpha));
        };
        draw_strip(left_edge, right_edge, 1.);
        // Only the narrow overflowing edges need additional clipped text draws.
        const FADE_STEPS: usize = 12;
        for (start, end, strength, reverse) in [
            (title_rect.left(), left_edge, left_strength, false),
            (right_edge, title_rect.right(), right_strength, true),
        ] {
            if strength <= 0. {
                continue;
            }
            for i in 0..FADE_STEPS {
                let a = i as f32 / FADE_STEPS as f32;
                let b = (i + 1) as f32 / FADE_STEPS as f32;
                let mid = (a + b) * 0.5;
                let ramp = if reverse { 1. - mid } else { mid };
                draw_strip(
                    start + (end - start) * a,
                    start + (end - start) * b,
                    1. - strength * (1. - ramp),
                );
            }
        }
        label(
            p,
            panel.min + vec2(0., padding + title_height + 13. * s),
            &item.metadata(),
            20. * s,
            t * 0.75,
            false,
        );
        // The text panel starts exactly at the label origin. Give the action
        // halos room outside that edge without relaxing the title marquee clip.
        let action_clip = poster_painter.with_clip_rect(panel.expand(12.).intersect(r));
        let menu_top = padding + title_height + 40. * s;
        let step = ((card.height() - menu_top - padding) / labels.len() as f32)
            .min(32. * s)
            .max(1.);
        let mut a = Action::None;
        for (i, label_text) in labels.iter().enumerate() {
            let rr = Rect::from_min_size(
                panel.min + vec2(0., menu_top + i as f32 * step),
                vec2(panel.width(), step),
            );
            let reserve = if i == 0 { 32. * s } else { 0. };
            let measured = p
                .layout_no_wrap(
                    label_text.clone(),
                    FontId::proportional(23. * s),
                    Color32::WHITE,
                )
                .size()
                .x;
            let label_size = 23. * s * ((rr.width() - reserve).max(1.) / measured.max(1.)).min(1.);
            if row(
                ui,
                &action_clip,
                rr,
                label_text,
                label_size,
                self.detail_index == i,
                ("detail", i),
                t,
            ) {
                a = Action::Detail(i);
            }
            if i == 0 && (!item.container() || item.kind == "Series") {
                let resume = if item.kind == "Series" {
                    self.current_episode()
                } else {
                    Some(item.clone())
                };
                if let Some(resume) = resume {
                    let x = (rr.left()
                        + p.layout_no_wrap(
                            label_text.clone(),
                            FontId::proportional(label_size),
                            Color32::WHITE,
                        )
                        .size()
                        .x
                        + 17. * s)
                        .min(rr.right() - 10. * s);
                    resume_ring(p, pos2(x, rr.center().y), 9. * s, &resume, t);
                }
            }
        }
        if item.user_data.playback_position_ticks > 0 {
            let fraction = item.user_data.playback_position_ticks as f32
                / item.run_time_ticks.unwrap_or(1).max(1) as f32;
            let rr = Rect::from_min_size(
                card.left_bottom() + vec2(0., -5. * s),
                vec2(card.width() * fraction.clamp(0., 1.), 5. * s),
            );
            poster_painter.rect_filled(rr, 0., Color32::from_rgb(214, 74, 63));
        }
        a
    }
    fn keyboard(&mut self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        if !self.keyboard && self.keyboard_slide.value <= 0.001 {
            return Action::None;
        }
        let width = (900. * s).min(r.width() * 0.88);
        let gap = 7. * s;
        let rowh = (58. * s).min(r.height() * 0.075);
        let h = rowh * 5. + gap;
        let center_y = r.bottom() - h / 2. - 16. * s
            + (1. - self.keyboard_slide.value.clamp(0., 1.)) * (h + 30. * s);
        let area = Rect::from_center_size(pos2(r.center().x, center_y), vec2(width, h));
        p.rect_filled(area.expand(10. * s), 16. * s, Color32::from_rgb(13, 13, 15));
        let shifted = self.shift;
        let letters = if self.symbols {
            if shifted {
                ["€£¥¢©®™°µ§", "…–—«»‘’“”", "×÷±≠≤≥∞"]
            } else {
                ["!@#$%^&*()", "[]{}<>\\|_", "+=/:;?-"]
            }
        } else {
            ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
        };
        let mut rows: Vec<Vec<(String, f32)>> = vec![];
        let chars = |line: &str| -> Vec<(String, f32)> {
            line.chars()
                .map(|c| {
                    (
                        if !self.symbols && (shifted || self.caps) {
                            c.to_uppercase().collect()
                        } else {
                            c.to_string()
                        },
                        1.,
                    )
                })
                .collect()
        };
        let mut numbers = chars(if shifted && !self.symbols {
            "!@#$%^&*()~"
        } else {
            "1234567890`"
        });
        numbers.push(("⌫".into(), 1.));
        rows.push(numbers);
        let mut q = chars(letters[0]);
        q.insert(0, ("symbols".into(), 0.75));
        q.push((if shifted || self.symbols { "'" } else { "@" }.into(), 1.25));
        rows.push(q);
        let mut home = chars(letters[1]);
        home.insert(0, (if self.symbols { "~" } else { ";" }.into(), 1.25));
        home.push(("done".into(), 1.75));
        rows.push(home);
        let mut lower = chars(letters[2]);
        lower.insert(0, ("shift".into(), 1.75));
        lower.extend([
            (",".into(), 1.),
            (".".into(), 1.),
            (
                if self.symbols && !shifted { "\"" } else { "/" }.into(),
                1.25,
            ),
        ]);
        rows.push(lower);
        rows.push(vec![
            ("clear".into(), 1.5),
            ("←".into(), 1.5),
            ("space".into(), 6.),
            ("→".into(), 1.5),
            ("close".into(), 1.5),
        ]);
        // Every row occupies the same twelve-unit rectangle, including gaps.
        let pitch = width / 12.;
        let mut a = Action::None;
        // While editing, only keyboard keys participate in directional focus.
        if self.keyboard {
            ui.ctx().data_mut(|d| {
                let f = d.get_temp_mut_or_default::<GestureFocus>(Id::new("gesture-focus"));
                f.targets.clear();
            });
        }
        for (i, line) in rows.iter().enumerate() {
            let mut x = area.left();
            for (j, (key, units)) in line.iter().enumerate() {
                let key = &key.as_str();
                let w = pitch * *units;
                let rr = Rect::from_min_size(
                    pos2(x + gap / 2., area.top() + gap / 2. + i as f32 * rowh),
                    vec2(w - gap, rowh - gap),
                );
                let caption = match *key {
                    "shift" if self.caps => "CAPS",
                    "shift" if self.shift => "shift •",
                    "shift" => "shift",
                    "symbols" if self.symbols => "ABC",
                    "symbols" => "#+=",
                    "←" => "left",
                    "→" => "right",
                    "⌫" => "delete",
                    _ => key,
                };
                let activated =
                    keyboard_key(ui, p, rr, caption, ("keyboard", i, j), s, *key == "done");
                // Match the hold popup's first alternative, including the active case/layer.
                let hint = match *key {
                    "shift" => Some("caps".to_owned()),
                    "⌫" => None,
                    _ => keyboard_alternates(key).into_iter().next(),
                };
                if let Some(hint) = hint {
                    let focused = ui.ctx().data(|d| {
                        d.get_temp::<GestureFocus>(Id::new("gesture-focus"))
                            .is_some_and(|f| {
                                f.enabled && f.selected == Some(ui.id().with(("keyboard", i, j)))
                            })
                    });
                    p.text(
                        rr.right_top() + vec2(-5. * s, 3. * s),
                        Align2::RIGHT_TOP,
                        hint,
                        FontId::proportional(10. * s),
                        Color32::from_gray(if focused { 85 } else { 145 }),
                    );
                }
                if self.keyboard && activated && self.key_alternatives.is_empty() {
                    self.key_anchor = Some(rr);
                    self.key_hold = Some(((*key).to_owned(), self.clock));
                    self.key_repeat = self.clock + 0.45;
                    if *key == "⌫" {
                        a = Action::Key((*key).to_owned());
                    }
                }
                x += w;
            }
        }
        if !self.keyboard {
            return Action::None;
        }
        let down = ui
            .ctx()
            .input(|i| i.pointer.primary_down() || i.key_down(Key::Enter));
        if let Some((key, started)) = self.key_hold.clone() {
            if down {
                if key == "⌫" && self.clock >= self.key_repeat {
                    a = Action::Key(key.clone());
                    self.key_repeat = self.clock + 0.07;
                } else if self.clock - started >= 0.45 && self.key_alternatives.is_empty() {
                    if key == "shift" {
                        a = Action::Key("caps".into());
                        self.key_hold = None;
                    } else {
                        self.key_alternatives = keyboard_alternates(&key);
                        if !self.key_alternatives.is_empty() {
                            ui.ctx().data_mut(|d| {
                                let f = d.get_temp_mut_or_default::<GestureFocus>(Id::new(
                                    "gesture-focus",
                                ));
                                f.selected = None;
                                f.keyboard_point = None;
                            });
                        }
                    }
                }
                ui.ctx().request_repaint();
            } else {
                self.key_hold = None;
                if key != "⌫" && self.key_alternatives.is_empty() {
                    a = Action::Key(key);
                }
            }
        }
        if !self.key_alternatives.is_empty() {
            ui.ctx().data_mut(|d| {
                let f = d.get_temp_mut_or_default::<GestureFocus>(Id::new("gesture-focus"));
                f.targets.clear();
            });
            let choices = self.key_alternatives.clone();
            let w = (55. * s).min(area.width() / choices.len() as f32);
            let anchor = self.key_anchor.unwrap_or(area);
            let popup_width = w * choices.len() as f32;
            let x = (anchor.center().x - popup_width / 2.)
                .clamp(area.left(), area.right() - popup_width);
            let y = (anchor.top() - 50. * s).max(r.top() + 6. * s);
            let popup = Rect::from_min_size(pos2(x, y), vec2(popup_width, 44. * s));
            p.rect_filled(popup.expand(5. * s), 10. * s, Color32::from_rgb(13, 13, 15));
            for (i, choice) in choices.iter().enumerate() {
                let rr = Rect::from_min_size(pos2(x + i as f32 * w, y), vec2(w - 2. * s, 44. * s));
                if keyboard_key(ui, p, rr, choice, ("keyboard-alternative", i), s, false) {
                    a = Action::Key(choice.clone());
                    self.key_alternatives.clear();
                    self.key_hold = None;
                    self.key_anchor = None;
                    ui.ctx().data_mut(|d| {
                        let f = d.get_temp_mut_or_default::<GestureFocus>(Id::new("gesture-focus"));
                        f.keyboard_point = Some(anchor.center());
                        f.selected = None;
                    });
                }
            }
        }
        a
    }
    fn login_ui(&self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        let x = r.left() + r.width() * 0.12;
        let y = r.top() + r.height() * 0.09;
        label_with_glow_mode(
            p,
            pos2(x, y),
            "aster",
            52. * s,
            1.,
            true,
            Id::new("login-brand-glow"),
            false,
        );
        label(
            p,
            pos2(x, y + 54. * s),
            "connect to Jellyfin",
            22. * s,
            0.65,
            false,
        );
        let w = (r.width() * 0.76).min(760. * s);
        let mut a = Action::None;
        for (i, (field, name, value)) in [
            (Field::Server, "server", self.server.clone()),
            (Field::Username, "username", self.username.clone()),
            (
                Field::Password,
                "password",
                "•".repeat(self.password.chars().count()),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let rr =
                Rect::from_min_size(pos2(x, y + 90. * s + i as f32 * 63. * s), vec2(w, 52. * s));
            p.rect_filled(rr, 6., black(0.65));
            p.rect_stroke(
                rr,
                6.,
                Stroke::new(
                    1.0_f32,
                    white(if self.keyboard && self.field == field {
                        0.9
                    } else {
                        0.22
                    }),
                ),
                StrokeKind::Inside,
            );
            label(
                p,
                rr.left_center() + vec2(12. * s, 0.),
                name,
                16. * s,
                0.6,
                false,
            );
            let clip = p.with_clip_rect(Rect::from_min_max(
                rr.min + vec2(125. * s, 0.),
                rr.max - vec2(8. * s, 0.),
            ));
            input_text(
                &clip,
                rr.left_center() + vec2(130. * s, 0.),
                &value,
                21. * s,
                1.,
                (self.keyboard && self.field == field).then_some(self.caret),
            );
            if hit(ui, rr, ("login-field", i)).clicked() {
                a = Action::Field(field);
            }
        }
        let connect = Rect::from_min_size(pos2(x, y + 285. * s), vec2(230. * s, 46. * s));
        if button(
            ui,
            p,
            connect,
            if self.busy {
                "connecting…"
            } else {
                "connect"
            },
            "connect",
            22. * s,
        ) && !self.busy
        {
            a = Action::Login;
        }
        a
    }
    fn filter_ui(&mut self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        let t = self.sheet.value.clamp(0., 1.);
        let y = r.top() + (1. - t) * r.height();
        p.rect_filled(r, 0., black(0.72 * t));
        let mut a = Action::None;
        for (i, (f, name)) in [
            (Filter::Search, "search"),
            (Filter::Genres, "genres"),
            (Filter::Lists, "my lists"),
        ]
        .into_iter()
        .enumerate()
        {
            let rr = Rect::from_min_size(
                pos2(r.left() + 34. * s + i as f32 * 177. * s, y + 16. * s),
                vec2(168. * s, 57. * s),
            );
            let response = hit(ui, rr, ("tab", i));
            let selected = self.filter == f;
            label_with_glow_mode(
                p,
                rr.left_center(),
                name,
                36. * s,
                t * if selected || response.hovered() {
                    1.
                } else {
                    0.78
                },
                selected || response.hovered(),
                ui.id().with(("tab", i)).with("row-glow"),
                !selected,
            );
            if response.clicked() {
                a = Action::FilterTab(f);
            }
        }
        let mut top = y + 92. * s;
        if !self.query.is_empty() || self.genre.is_some() || self.favorite_only {
            let rr = Rect::from_min_size(
                pos2(r.left() + 38. * s, top),
                vec2(r.width() - 76. * s, 35. * s),
            );
            if row(
                ui,
                p,
                rr,
                "clear filters",
                24. * s,
                false,
                "clear-filters",
                t,
            ) {
                a = Action::All;
            }
            top += 40. * s;
        }
        if self.filter == Filter::Search {
            let rr = Rect::from_min_size(
                pos2(r.left() + 35. * s, top),
                vec2(r.width() - 70. * s, 45. * s),
            );
            let response = hit(ui, rr, "query");
            let focused = response.hovered() || (self.keyboard && self.field == Field::Search);
            let radius = (22. * s).round().clamp(0., 255.) as u8;
            if focused {
                // Nested rounded strokes approximate a soft halo without a texture allocation.
                for i in (1..=6).rev() {
                    let spread = i as f32 * s;
                    p.rect_stroke(
                        rr.expand(spread),
                        radius.saturating_add(spread.round() as u8),
                        Stroke::new(2. * s, white(t * 0.045 * (7 - i) as f32 / 6.)),
                        StrokeKind::Middle,
                    );
                }
            }
            p.rect_stroke(
                rr,
                radius,
                Stroke::new(1.0_f32, white(if focused { t } else { 0.65 * t })),
                StrokeKind::Inside,
            );
            let clip = p.with_clip_rect(rr.shrink(8.));
            input_text(
                &clip,
                rr.left_center() + vec2(18. * s, 0.),
                if self.query.is_empty() && !self.keyboard {
                    "what do you want to watch?"
                } else {
                    &self.query
                },
                22. * s,
                t,
                (self.keyboard && self.field == Field::Search).then_some(self.caret),
            );
            if response.clicked() {
                a = Action::Field(Field::Search);
            }
            top += 57. * s;
        }
        let bottom = r.bottom() - if self.keyboard { 280. * s } else { 20. * s };
        let step = 31. * s;
        let count = ((bottom - top + (1. - t) * r.height()) / step)
            .floor()
            .max(0.) as usize;
        match self.filter {
            Filter::Search => {
                self.list_offset = self
                    .list_offset
                    .min(self.visible.len().saturating_sub(count.max(1)));
                for (i, &j) in self
                    .visible
                    .iter()
                    .enumerate()
                    .skip(self.list_offset)
                    .take(count)
                {
                    let rr = Rect::from_min_size(
                        pos2(
                            r.left() + 38. * s,
                            top + (i - self.list_offset) as f32 * step,
                        ),
                        vec2(r.width() - 76. * s, step),
                    );
                    let clip = p.with_clip_rect(rr);
                    if row(
                        ui,
                        &clip,
                        rr,
                        &self.items[j].name,
                        22. * s,
                        false,
                        ("result", i),
                        t,
                    ) {
                        a = Action::SearchResult(i);
                    }
                }
                if self.visible.is_empty() {
                    label(
                        p,
                        pos2(r.left() + 38. * s, top + 15. * s),
                        "no matches",
                        21. * s,
                        0.7 * t,
                        false,
                    );
                }
            }
            Filter::Genres => {
                let mut genres = self
                    .items
                    .iter()
                    .flat_map(|x| x.genres.iter().cloned())
                    .collect::<Vec<_>>();
                genres.sort();
                genres.dedup();
                self.list_offset = self
                    .list_offset
                    .min(genres.len().saturating_sub(count.max(1)));
                for (i, g) in genres
                    .into_iter()
                    .enumerate()
                    .skip(self.list_offset)
                    .take(count)
                {
                    let rr = Rect::from_min_size(
                        pos2(
                            r.left() + 38. * s,
                            top + (i - self.list_offset) as f32 * step,
                        ),
                        vec2(r.width() - 76. * s, step),
                    );
                    if row(ui, p, rr, &g, 23. * s, false, ("genre", i), t) {
                        a = Action::Genre(g);
                    }
                }
            }
            Filter::Lists => {
                let mut lists = vec![
                    ("all titles".to_string(), Action::All),
                    ("favorites".to_string(), Action::FavoriteFilter),
                ];
                lists.extend(
                    self.playlists
                        .iter()
                        .cloned()
                        .map(|x| (x.name.clone(), Action::OpenList(x))),
                );
                self.list_offset = self
                    .list_offset
                    .min(lists.len().saturating_sub(count.max(1)));
                for (i, (name, act)) in lists
                    .into_iter()
                    .enumerate()
                    .skip(self.list_offset)
                    .take(count)
                {
                    let rr = Rect::from_min_size(
                        pos2(
                            r.left() + 38. * s,
                            top + (i - self.list_offset) as f32 * step,
                        ),
                        vec2(r.width() - 76. * s, step),
                    );
                    if row(ui, p, rr, &name, 24. * s, false, ("list", i), t) {
                        a = act;
                    }
                }
            }
        }
        a
    }
    fn overview_ui(&mut self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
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
            .data(|d| d.get_temp::<GestureFocus>(Id::new("gesture-focus")))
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
        // The artwork enters from the right; the controls enter independently from the left.
        let x = r.left() + 62. * s - r.width() * (1. - t);
        let w = r.width() * 0.57;
        let mut a = Action::None;
        let start = if let Some(logo) = self.image(&item, "Logo") {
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
        if self.browsing {
            let mut entries: Vec<(String, Action)> = vec![];
            if self.season.is_none() {
                let mut seasons = self
                    .episodes
                    .iter()
                    .filter_map(|e| e.parent_index_number)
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
            if self.season.is_none() && !entries.is_empty() {
                let available = (r.bottom() - start - 22. * s).max(0.);
                let step = (126. * s).min(available);
                if step < 32. * s {
                    return a;
                }
                let count = (available / step).floor().max(1.) as usize;
                self.list_offset = self.list_offset.min(entries.len().saturating_sub(count));
                for (i, (name, act)) in entries
                    .into_iter()
                    .enumerate()
                    .skip(self.list_offset)
                    .take(count)
                {
                    let rr = Rect::from_min_size(
                        pos2(x, start + (i - self.list_offset) as f32 * step),
                        vec2(w, step),
                    );
                    let response = hit(ui, rr, ("episode", i));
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
                    let art = season_item
                        .as_ref()
                        .and_then(|season| self.image(season, "Primary"));
                    if let Some(texture) = art.or_else(|| self.image(&item, "Primary")) {
                        tex_fit(p, cover, &texture, t);
                    } else {
                        p.rect_filled(cover, 0., white(t * 0.06));
                    }
                    let text_x = cover.right() + 16. * s;
                    let clipped = p.with_clip_rect(Rect::from_min_max(
                        pos2(text_x - 8. * s, rr.top()),
                        rr.right_bottom(),
                    ));
                    label(
                        &clipped,
                        pos2(text_x, rr.center().y),
                        &name,
                        23. * s,
                        t * if response.hovered() { 1. } else { 0.78 },
                        response.hovered(),
                    );
                    if response.clicked() {
                        a = act;
                    }
                }
                return a;
            }
            if self.season.is_some() || entries.is_empty() {
                for e in self
                    .episodes
                    .iter()
                    .filter(|e| self.season.is_none_or(|s| e.parent_index_number == Some(s)))
                {
                    entries.push((
                        format!("{:02}  {}", e.index_number.unwrap_or(0), e.name),
                        Action::Play(e.clone(), true),
                    ));
                }
            }
            let step = 37. * s;
            let count = ((r.bottom() - start - 22. * s) / step).floor().max(1.) as usize;
            self.list_offset = self.list_offset.min(entries.len().saturating_sub(count));
            for (i, (name, act)) in entries
                .into_iter()
                .enumerate()
                .skip(self.list_offset)
                .take(count)
            {
                let rr = Rect::from_min_size(
                    pos2(x, start + (i - self.list_offset) as f32 * step),
                    vec2(w, step),
                );
                if row(ui, p, rr, &name, 23. * s, false, ("episode", i), t) {
                    a = act;
                }
            }
            return a;
        }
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
                let response = hit(ui, rr, "read-more");
                label(p, rr.left_center(), toggle, 18. * s, t, response.hovered());
                p.line_segment(
                    [
                        pos2(rr.left(), rr.bottom() - 1. * s),
                        pos2(rr.right(), rr.bottom() - 1. * s),
                    ],
                    Stroke::new(
                        1.0_f32,
                        white(t * if response.hovered() { 1. } else { 0.65 }),
                    ),
                );
                if response.clicked() {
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
    fn save_languages(&mut self) {
        let result = (|| -> Result<(), String> {
            let path = jellyfin::SavedSession::path()?.with_file_name("language-priorities.json");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(
                path,
                serde_json::to_vec(&self.language_priorities).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())
        })();
        if let Err(e) = result {
            self.notify(e);
        }
    }
    fn close_language_menu(&mut self) {
        if self.language_remove {
            self.language_remove = false;
            self.language_index = self.language_focus[self.language_menu.unwrap_or(false) as usize];
        } else if self.language_add {
            self.language_add = false;
            self.language_index = self.language_focus[self.language_menu.unwrap_or(false) as usize];
        } else {
            if let Some(sub) = self.language_menu.take() {
                self.language_focus[sub as usize] = self.language_index;
            }
        }
        self.language_hold = None;
        self.language_drag = false;
        self.language_delta = 0.;
    }
    fn language_choices(&self, sub: bool) -> Vec<String> {
        let mut codes: Vec<String> = "ara bul ces chi dan deu dut ell eng fin fra heb hin hun ind ita jpn kor nor pol por ron rus spa swe tha tur ukr vie".split_whitespace().map(str::to_owned).collect();
        if sub {
            codes.insert(0, "no".into());
        }
        codes.retain(|c| !self.language_priorities[sub as usize].contains(c));
        codes
    }
    fn open_language_child(&mut self, sub: bool) {
        let k = sub as usize;
        self.language_focus[k] = self.language_index;
        self.language_add = self.language_index == self.language_priorities[k].len();
        self.language_remove = !self.language_add;
        self.language_index = 0;
        self.language_parent_scroll.target = self.language_focus[k] as f32;
        self.language_scroll.set(0.);
        self.language_hold = None;
        self.language_drag = false;
        self.language_delta = 0.;
    }
    fn language_input(&mut self, ctx: &Context, pan: f32) {
        let Some(sub) = self.language_menu else {
            return;
        };
        let k = sub as usize;
        let (pressed, held, released, enter, up, down, now) = ctx.input(|i| {
            (
                i.pointer.button_pressed(PointerButton::Primary),
                i.pointer.button_down(PointerButton::Primary),
                i.pointer.button_released(PointerButton::Primary),
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.time,
            )
        });
        let n = self.language_priorities[k].len();
        if pressed {
            self.language_hold = Some(now);
            self.language_drag = false;
        }
        if held
            && !self.language_add
            && !self.language_remove
            && self.language_index < n
            && self.language_hold.is_some_and(|t| now - t >= 0.25)
        {
            self.language_drag = true;
        }
        self.language_delta += pan
            + if up {
                -35.
            } else if down {
                35.
            } else {
                0.
            };
        let count = if self.language_remove {
            2
        } else if self.language_add {
            self.language_choices(sub).len() + 1
        } else {
            n + 1
        };
        if self.language_delta.abs() >= 30. {
            let dir = self.language_delta.signum() as isize;
            self.language_delta = 0.;
            let max = if self.language_drag {
                n.saturating_sub(1)
            } else {
                count.saturating_sub(1)
            };
            let next = (self.language_index as isize + dir).clamp(0, max as isize) as usize;
            if self.language_drag && next != self.language_index {
                self.language_priorities[k].swap(self.language_index, next);
                self.save_languages();
            }
            self.language_index = next;
        }
        if enter || (released && self.language_hold.is_some() && !self.language_drag) {
            if self.language_remove {
                let old = self.language_focus[k];
                if self.language_index == 0 && old < n {
                    self.language_priorities[k].remove(old);
                    self.save_languages();
                }
                self.language_remove = false;
                self.language_index = old.min(self.language_priorities[k].len());
            } else if self.language_add {
                if let Some(code) = self.language_choices(sub).get(self.language_index).cloned() {
                    self.language_priorities[k].push(code);
                    self.save_languages();
                }
                self.language_add = false;
                self.language_index = self.language_priorities[k].len().saturating_sub(1);
            } else {
                self.open_language_child(sub);
            }
        }
        if released {
            self.language_hold = None;
            self.language_drag = false;
        }
        if self.language_add || self.language_remove {
            self.language_scroll.target = self.language_index as f32;
        } else {
            self.language_parent_scroll.target = self.language_index as f32;
        }
    }
    fn language_label(code: &str) -> &str {
        match code {
            "no" => "off",
            "eng" => "English",
            "jpn" => "Japanese",
            "ron" => "Romanian",
            "fra" => "French",
            "deu" => "German",
            "spa" => "Spanish",
            "ita" => "Italian",
            "kor" => "Korean",
            "chi" => "Chinese",
            "rus" => "Russian",
            _ => code,
        }
    }
    fn language_rows(&self, sub: bool) -> Vec<String> {
        let mut rows = self.language_priorities[sub as usize].clone();
        rows.push("add language".into());
        rows
    }
    fn language_child_rows(&self, sub: bool) -> Vec<String> {
        if self.language_remove {
            vec!["remove".into(), "cancel".into()]
        } else {
            let mut rows = self.language_choices(sub);
            rows.push("cancel".into());
            rows
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn language_ui(
        &self,
        p: &Painter,
        r: Rect,
        s: f32,
        rows: &[String],
        scroll: f32,
        index: usize,
        active: bool,
        dim: f32,
    ) {
        let y = r.center().y - scroll * MENU_ROW_HEIGHT * s;
        for (i, code) in rows.iter().enumerate() {
            let focused = i == index;
            label(
                p,
                pos2(r.left(), y + i as f32 * MENU_ROW_HEIGHT * s),
                Self::language_label(code),
                MENU_FONT_SIZE * s,
                dim * if focused { 1. } else { 0.65 },
                focused && active,
            );
        }
    }
    fn settings(&mut self, ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
        let x = r.left();
        let y = r.center().y - (self.settings_scroll.value + 0.5) * MENU_ROW_HEIGHT * s;
        if self.page == Page::Settings {
            ui.ctx().data_mut(|d| {
                let f = d.get_temp_mut_or_default::<GestureFocus>(Id::new("gesture-focus"));
                if f.selected.is_none() {
                    f.selected = self.settings_selection;
                }
            });
        }
        let selected = if self.page == Page::Settings {
            ui.ctx()
                .data(|d| d.get_temp::<GestureFocus>(Id::new("gesture-focus")))
                .and_then(|f| f.selected)
        } else {
            self.settings_selection
        };
        self.settings_scroll.target = (1usize..if cfg!(debug_assertions) { 9 } else { 8 })
            .find(|i| selected == Some(ui.id().with(("settings", *i))))
            .unwrap_or(1) as f32;
        let mut a = Action::None;
        for (i, (text, act)) in [
            (format!("server: {}", self.server), Action::None),
            (
                format!(
                    "background trailers: {}",
                    if self.autoplay_trailer { "on" } else { "off" }
                ),
                Action::TrailerToggle,
            ),
            (
                format!(
                    "invert grid movement: {}",
                    if self.invert_grid_pan { "on" } else { "off" }
                ),
                Action::InvertGridPan,
            ),
            ("preferred audio".into(), Action::LanguageMenu(false)),
            ("preferred subtitles".into(), Action::LanguageMenu(true)),
            ("toggle fullscreen".into(), Action::ToggleFull),
            ("quit aster".into(), Action::Quit),
            ("sign out".into(), Action::Logout),
            ("developer options".into(), Action::Developer),
        ]
        .into_iter()
        .enumerate()
        {
            if i == 8 && !cfg!(debug_assertions) {
                continue;
            }
            let rr = Rect::from_min_size(
                pos2(x, y + i as f32 * MENU_ROW_HEIGHT * s),
                vec2(r.width().max(1.), MENU_ROW_HEIGHT * s),
            );
            if self.page == Page::Settings && self.language_menu.is_none() && i != 0 {
                if row(
                    ui,
                    p,
                    rr,
                    &text,
                    MENU_FONT_SIZE * s,
                    false,
                    ("settings", i),
                    1.,
                ) {
                    a = act;
                }
            } else {
                label(
                    p,
                    rr.left_center(),
                    &text,
                    MENU_FONT_SIZE * s,
                    0.78 - 0.43 * self.language_slide.value.clamp(0., 1.),
                    false,
                );
            }
        }
        if self.page == Page::Settings {
            self.settings_selection = ui
                .ctx()
                .data(|d| d.get_temp::<GestureFocus>(Id::new("gesture-focus")))
                .and_then(|f| f.selected);
        }
        a
    }
    fn playback(&mut self, _ui: &mut Ui, p: &Painter, r: Rect, s: f32) -> Action {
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
        label(p, r.min + vec2(36. * s, 22. * s), &title, 24. * s, a, false);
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
        let pos = if self.scrub_active {
            self.scrub_target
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
        let thumb_radius = if self.scrub_active {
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
        if self.scrub_active {
            let w = (200. * s).min(r.width() - 24. * s).max(1.);
            let center = thumb.x.clamp(r.left() + w / 2., r.right() - w / 2.);
            let bottom = track.top() - 42. * s;
            let time_rect =
                Rect::from_center_size(pos2(center, bottom - 15. * s), vec2(w, 30. * s));
            p.rect_filled(time_rect, 5., black(0.9 * a));
            centered(p, time_rect, &clock_time(pos), 18. * s, white(a));
            if let Some((second, texture)) = &self.scrub_preview {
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
fn has_constellation(page: Page) -> bool {
    matches!(page, Page::Login | Page::Menu | Page::Settings)
}
fn scene_scale(viewport: Rect, scale: f32) -> emath::TSTransform {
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
        let mut shape = entry.shape.clone();
        shape.transform(transform);
        overlay
            .with_clip_rect((transform * entry.clip_rect).intersect(viewport))
            .add(shape);
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.1);
        self.last = now;
        let focused = ctx.input(|i| i.focused);
        ctx.set_cursor_icon(CursorIcon::None);
        if focused {
            ctx.send_viewport_cmd(ViewportCommand::CursorVisible(false));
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
        self.clock += dt;
        let old_scope = (self.page, self.keyboard);
        self.replies(ctx);
        self.controls_input(ctx, dt);
        if self.page == Page::Playing
            && self.scrub_active
            && !self.scrub_pending
            && self.clock - self.scrub_changed >= 0.12
        {
            let second = self.scrub_target.floor() as i64;
            if self.scrub_requested != Some(second) {
                if let (Some(api), Some(item)) = (self.session.clone(), self.playback_item.clone())
                {
                    self.scrub_requested = Some(second);
                    self.scrub_pending = true;
                    let generation = self.scrub_generation;
                    self.job(ctx, move || {
                        Reply::ScrubPreview(
                            generation,
                            second,
                            api.trickplay_preview(&item.id, second).map(|img| {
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
            self.forward_preview.update(dt, 18.);
        }
        if old_scope != (self.page, self.keyboard) {
            ctx.data_mut(|d| d.remove::<GestureFocus>(Id::new("gesture-focus")));
            self.focus_pan = Vec2::ZERO;
        }
        self.animate(ctx, dt, ctx.screen_rect());
        self.keyboard_slide.target = if self.keyboard { 1. } else { 0. };
        self.keyboard_slide.update(dt, 18.);
        if old_scope != (self.page, self.keyboard) {
            ctx.data_mut(|d| d.remove::<GestureFocus>(Id::new("gesture-focus")));
        }
        if old_scope.0 != self.page || self.back_commit.is_some() {
            self.start_page_transition(old_scope.0);
        }
        self.page_scale.update(dt, 13.);
        if !self.back_tracking {
            self.back_preview.update(dt, 18.);
        }
        let preview = self.back_preview.value.clamp(0., 1.);
        let settings_forward = self.page == Page::Menu
            && self.menu_index == self.libraries.len()
            && self.forward_preview.value > 0.001;
        self.quit_slide.target = if self.quit_open { 1. } else { 0. };
        if self.page == Page::Menu && !self.quit_open && self.back_tracking {
            self.quit_slide.value = preview;
            self.quit_slide.velocity = self.back_preview.velocity;
        } else if let Some(progress) = self.quit_swipe {
            self.quit_slide.value = 1. - progress;
        } else {
            self.quit_slide.update(dt, 16.);
        }
        self.quit_scroll.target = self.quit_index as f32;
        self.quit_scroll.update(dt, 18.);
        self.menu_scroll.target = self.menu_index as f32;
        self.menu_scroll.update(dt, 18.);
        self.settings_scroll.update(dt, 18.);
        if self.language_menu.is_some() && !self.language_add && !self.language_remove {
            self.language_parent_scroll.target = self.language_index as f32;
        }
        self.language_parent_scroll.update(dt, 18.);
        self.language_scroll.update(dt, 18.);
        self.language_slide.target = if self.language_menu.is_some() { 1. } else { 0. };
        self.language_slide.update(dt, 16.);
        self.language_child_slide.target = if self.language_add || self.language_remove {
            1.
        } else {
            0.
        };
        self.language_child_slide.update(dt, 16.);
        self.settings_slide.target = if self.page == Page::Settings { 1. } else { 0. };
        if self.page == Page::Settings && self.back_tracking {
            self.settings_slide.value = 1. - preview;
            self.settings_slide.velocity = -self.back_preview.velocity;
        } else if settings_forward {
            self.settings_slide.value = self.forward_preview.value;
            self.settings_slide.velocity = self.forward_preview.velocity;
        } else {
            self.settings_slide.update(dt, 16.);
        }
        // Enter from below, leave above; keep horizontal column springs independent.
        for (spring, open) in [
            (
                &mut self.settings_y,
                self.page == Page::Settings || settings_forward,
            ),
            (&mut self.language_y, self.language_menu.is_some()),
            (
                &mut self.language_child_y,
                self.language_add || self.language_remove,
            ),
        ] {
            if open && spring.target < 0. && spring.value <= -0.99 {
                spring.set(1.);
            }
            spring.target = if open {
                0.
            } else if spring.target == 1. {
                1.
            } else {
                -1.
            };
            spring.update(dt, 16.);
        }
        if self.page == Page::Settings && self.back_tracking {
            self.settings_y.value = -preview;
            self.settings_y.velocity = -self.back_preview.velocity;
        } else if settings_forward {
            self.settings_y.value = 1. - self.forward_preview.value;
            self.settings_y.velocity = -self.forward_preview.velocity;
        }
        // Preview the next column without changing the committed navigation state.
        if let Some(q) = self.settings_forward_swipe {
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
                self.language_child_slide.value = q;
                self.language_child_y.value = 1. - q;
                self.language_child_y.target = 1.;
                self.language_child_y.velocity = 0.;
            } else {
                let sub = self.settings_scroll.target as usize == 4;
                self.language_exit_rows = self.language_rows(sub);
                self.language_exit_index = self.language_focus[sub as usize]
                    .min(self.language_exit_rows.len().saturating_sub(1));
                self.language_slide.value = q;
                self.language_y.value = 1. - q;
                self.language_y.target = 1.;
                self.language_y.velocity = 0.;
            }
        }
        if let Some(q) = self.settings_back_swipe {
            if self.language_add || self.language_remove {
                self.language_child_slide.value = 1. - q;
                self.language_child_y.value = -q;
            } else {
                self.language_slide.value = 1. - q;
                self.language_y.value = -q;
            }
        }
        // Shared-grid transitions use the original live layout, not a second zoom.
        if preview > 0. && self.page == Page::Detail && !self.keyboard {
            self.detail.value = 1. - preview;
            self.detail.velocity = -self.back_preview.velocity;
        }
        if preview > 0. && self.page == Page::Overview && !self.browsing && !self.keyboard {
            self.overview.value = 1. - preview;
            self.overview.velocity = -self.back_preview.velocity;
        }
        if preview > 0. && self.page == Page::Filter && !self.keyboard {
            self.sheet.value = 1. - preview;
            self.sheet.velocity = -self.back_preview.velocity;
        }
        if self.page == Page::Grid && self.forward_preview.value > 0.001 {
            self.detail.value = self.forward_preview.value;
        }
        if self.page == Page::Detail && (self.forward_drag || self.forward_preview.value > 0.001) {
            self.overview.value = self.forward_preview.value;
            self.overview.velocity = self.forward_preview.velocity;
        }
        let drawn_scope = (self.page, self.keyboard);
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
                if has_constellation(self.page) {
                    self.constellation(&p, viewport, 1.);
                }
                let scene_start =
                    ctx.graphics(|g| g.get(layer).map_or(0, |list| list.all_entries().count()));
                if !has_constellation(self.page) {
                    p.rect_filled(viewport, 0., Color32::BLACK);
                }
                ui.ctx().data_mut(|d| {
                    let key = Id::new("gesture-focus");
                    let mut f = d.get_temp::<GestureFocus>(key).unwrap_or_default();
                    f.enabled = matches!(
                        self.page,
                        Page::Login
                            | Page::Filter
                            | Page::Overview
                            | Page::Settings
                            | Page::Developer
                            | Page::KeyboardTest
                    );
                    f.targets.clear();
                    d.insert_temp(key, f);
                });
                if self.keyboard {
                    ui.ctx().data_mut(|d| {
                        let key = Id::new("gesture-focus");
                        let mut f = d.get_temp::<GestureFocus>(key).unwrap_or_default();
                        f.enabled = false;
                        d.insert_temp(key, f);
                    });
                }
                let mut a = match self.page {
                    Page::Login => self.login_ui(ui, &p, r, s),
                    Page::Menu | Page::Settings => {
                        let t = self.settings_slide.value.clamp(0., 1.);
                        let active = self.page == Page::Settings;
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
                            .chain(std::iter::once(width("settings")))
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
                            self.language_exit_index = if self.language_add || self.language_remove
                            {
                                self.language_focus[sub as usize]
                            } else {
                                self.language_index
                            };
                            if self.language_add || self.language_remove {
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
                        if t > 0.001 || active {
                            let split = r.left() + (65. - 38. * t) * s + menu_width + gap - shift;
                            let lx = split + settings_width + gap;
                            let cx = lx + parent_width + gap;
                            let panel = Rect::from_min_size(
                                pos2(split, r.top() + self.settings_y.value * r.height()),
                                vec2(settings_width, r.height()),
                            );
                            let painter = p.with_clip_rect(r.intersect(Rect::from_min_max(
                                pos2(split, r.top()),
                                pos2(lx - gap, r.bottom()),
                            )));
                            let result = self.settings(ui, &painter, panel, s);
                            if self.language_menu.is_some() || l > 0.001 {
                                let child = self.language_add || self.language_remove;
                                let index = self.language_exit_index;
                                let scroll = if self.language_menu.is_none()
                                    && self.settings_forward_swipe.is_some()
                                {
                                    index as f32
                                } else {
                                    self.language_parent_scroll.value
                                };
                                let lp = Rect::from_min_size(
                                    pos2(lx, r.top() + self.language_y.value * r.height()),
                                    vec2(parent_width, r.height()),
                                );
                                self.language_ui(
                                    &p.with_clip_rect(r),
                                    lp,
                                    s,
                                    &parent_rows,
                                    scroll,
                                    index,
                                    self.language_menu.is_some() && !child,
                                    1. - 0.65 * c,
                                );
                                if child
                                    || c > 0.001
                                    || (self.language_child_y.target == -1.
                                        && self.language_child_y.value > -1.)
                                {
                                    let index = self.language_child_exit_index;
                                    let scroll = if child {
                                        self.language_scroll.value
                                    } else {
                                        self.language_child_exit_scroll
                                    };
                                    let cp = Rect::from_min_size(
                                        pos2(
                                            cx,
                                            r.top() + self.language_child_y.value * r.height(),
                                        ),
                                        vec2((r.right() - cx).max(1.), r.height()),
                                    );
                                    // Move the entire scroll viewport, not an unbounded list of labels.
                                    self.language_ui(
                                        &p.with_clip_rect(r.intersect(cp)),
                                        cp,
                                        s,
                                        &self.language_child_exit_rows,
                                        scroll,
                                        index,
                                        child,
                                        1.,
                                    );
                                }
                            }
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
                        let key = Id::new("gesture-focus");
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
                                let key = Id::new("gesture-focus");
                                let mut f = d.get_temp::<GestureFocus>(key).unwrap_or_default();
                                f.enabled = false;
                                d.insert_temp(key, f);
                            });
                            self.filter_ui(ui, &p, r, s);
                            Action::None
                        } else {
                            self.filter_ui(ui, &p, r, s)
                        }
                    }
                    Page::Developer => {
                        let rr = Rect::from_center_size(
                            r.center(),
                            vec2(r.width() * 0.7, MENU_ROW_HEIGHT * s),
                        );
                        if row(
                            ui,
                            &p,
                            rr,
                            "soft keyboard test",
                            MENU_FONT_SIZE * s,
                            false,
                            "keyboard-test",
                            1.,
                        ) {
                            Action::KeyboardTest
                        } else {
                            Action::None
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
                            &self.keyboard_test,
                            26. * s,
                            1.,
                            self.keyboard.then_some(self.caret),
                        );
                        if hit(ui, rr, "test-field").clicked() {
                            Action::Field(Field::Test)
                        } else {
                            Action::None
                        }
                    }
                    Page::Playing => self.playback(ui, &p, r, s),
                };
                if (self.keyboard || self.keyboard_slide.value > 0.001)
                    && matches!(self.page, Page::Login | Page::Filter | Page::KeyboardTest)
                {
                    let focus = ui.ctx().data_mut(|d| {
                        let key = Id::new("gesture-focus");
                        let mut f = d.get_temp::<GestureFocus>(key).unwrap_or_default();
                        let saved = f.clone();
                        f.enabled = self.keyboard;
                        d.insert_temp(key, f);
                        saved
                    });
                    let k = self.keyboard(ui, &p, r, s);
                    if !self.keyboard {
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(Id::new("gesture-focus"), focus));
                    }
                    if !matches!(k, Action::None) {
                        a = k;
                    }
                }
                if !self.status.is_empty() && self.clock - self.status_at < 7. {
                    let yy = if self.keyboard {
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
                self.last_scene = ctx.graphics(|g| {
                    g.get(layer)
                        .map(|list| list.all_entries().skip(scene_start).cloned().collect())
                        .unwrap_or_default()
                });
                self.last_scene_textures = self.textures.values().cloned().collect();
                ctx.data_mut(|d| {
                    let cache = d.get_temp_mut_or_default::<GlowCache>(glow_cache_id());
                    self.last_scene_textures
                        .extend(cache.values().map(|(texture, _, _)| texture.clone()));
                });
                if let Some(texture) = self
                    .player
                    .as_ref()
                    .and_then(|player| player.texture.clone())
                {
                    self.last_scene_textures.push(texture);
                }
                if progress < 0.999 {
                    if self.page_forward {
                        ctx.transform_layer_shapes(layer, scene_scale(viewport, scale));
                        self.paint_live_background(
                            &p,
                            viewport,
                            self.outgoing_page,
                            1. + 0.16 * progress,
                            1. - progress,
                        );
                        paint_scene(
                            &p,
                            viewport,
                            &self.outgoing_scene,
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
                            self.outgoing_page,
                            1. - 0.16 * progress,
                            1.,
                        );
                        paint_scene(&p, viewport, &self.outgoing_scene, 1. - 0.16 * progress, 1.);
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
                            &self.last_scene,
                            1. + 0.16 * (1. - progress),
                            progress,
                        );
                    }
                } else {
                    self.outgoing_scene.clear();
                    self.outgoing_textures.clear();
                    if preview > 0.001
                        && !self.keyboard
                        && !matches!(
                            self.page,
                            Page::Detail
                                | Page::Filter
                                | Page::Settings
                                | Page::Menu
                                | Page::Overview
                        )
                    {
                        let parent = if self.page == Page::Grid && !self.back_visual_swipe {
                            self.parent_scenes
                                .iter()
                                .rev()
                                .find(|(page, _, _)| *page == Page::Menu)
                        } else {
                            self.parent_scenes.last()
                        };
                        if let Some((page, scene, _)) = parent {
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
                            paint_scene(&p, viewport, scene, 1. + 0.16 * (1. - preview), preview);
                        }
                    }
                }
                if self.page == Page::Menu
                    && self.menu_index < self.libraries.len()
                    && self.forward_preview.value > 0.001
                {
                    let t = self.forward_preview.value.clamp(0., 1.);
                    let warm = self
                        .libraries
                        .get(self.menu_index)
                        .and_then(|lib| self.warm_libraries.get(&lib.id))
                        .cloned();
                    if let Some(items) = warm {
                        let layer =
                            LayerId::new(Order::Foreground, Id::new("forward-grid-preview"));
                        let painter = ctx.layer_painter(layer).with_clip_rect(viewport);
                        let mut painter = painter;
                        painter.set_opacity(t);
                        painter.rect_filled(viewport, 0., Color32::BLACK);
                        let pitch = vec2(142. * s, 210. * s) * (0.84 + 0.16 * t);
                        if !items.is_empty() {
                            let nx = (r.width() / pitch.x / 2.).ceil() as i32;
                            let ny = (r.height() / pitch.y / 2.).ceil() as i32;
                            for y in -ny..=ny {
                                for x in -nx..=nx {
                                    let i = motion::index(x, y, items.len());
                                    let rect = Rect::from_center_size(
                                        r.center() + vec2(x as f32 * pitch.x, y as f32 * pitch.y),
                                        pitch - vec2(7., 7.) * s,
                                    );
                                    self.poster(&painter, rect, &items[i], 1.);
                                }
                            }
                        }
                    }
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
                    let key = Id::new("gesture-focus");
                    let mut f = d.get_temp::<GestureFocus>(key).unwrap_or_default();
                    if !f.targets.iter().any(|(id, _)| Some(*id) == f.selected) {
                        f.selected = f.targets.first().map(|(id, _)| *id);
                    }
                    f.activate = false;
                    d.insert_temp(key, f);
                });
                if drawn_scope != (self.page, self.keyboard) {
                    ctx.data_mut(|d| d.remove::<GestureFocus>(Id::new("gesture-focus")));
                    self.focus_pan = Vec2::ZERO;
                }
            });
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Item {
        Item {
            id: "sample".to_owned(),
            name: "Example series".to_owned(),
            kind: "Series".to_owned(),
            genres: vec!["Drama".to_owned()],
            overview: Some("An example description used to exercise the layout.".to_owned()),
            ..Default::default()
        }
    }
    #[test]
    fn filter_and_details_without_server() {
        let ctx = Context::default();
        let mut app = App::new(&ctx);
        app.items = vec![
            sample(),
            Item {
                name: "Different".into(),
                ..Default::default()
            },
        ];
        app.query = "drama".into();
        app.rebuild();
        assert_eq!(app.visible, vec![0]);
        app.open(&ctx, 0);
        assert!(app.page == Page::Detail);
        assert_eq!(app.selected.as_ref().unwrap().name, "Example series");
        app.back(&ctx);
        assert!(app.page == Page::Grid);
    }
    #[test]
    fn headless_screen_layout_smoke() {
        for size in [vec2(1280., 720.), vec2(2560., 1440.), vec2(800., 600.)] {
            let ctx = Context::default();
            let mut app = App::new(&ctx);
            app.items = vec![sample()];
            app.rebuild();
            app.selected = Some(sample());
            app.detail.set(1.);
            app.overview.set(1.);
            app.sheet.set(1.);
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let rect = ui.max_rect();
                    let p = ui.painter().clone();
                    let scale = (rect.height() / 810.).min(rect.width() / 1100.).max(0.35);
                    let _ = app.menu(ui, &p, rect, scale);
                    let _ = app.login_ui(ui, &p, rect, scale);
                    app.page = Page::Grid;
                    let _ = app.grid(ui, &p, rect, scale);
                    app.page = Page::Detail;
                    let _ = app.detail_panel(ui, &p, rect, scale);
                    app.page = Page::Overview;
                    let _ = app.overview_ui(ui, &p, rect, scale);
                    app.page = Page::Filter;
                    let _ = app.filter_ui(ui, &p, rect, scale);
                    let _ = app.keyboard(ui, &p, rect, scale);
                });
            });
            assert!(!output.shapes.is_empty());
            assert!(!ctx
                .tessellate(output.shapes, output.pixels_per_point)
                .is_empty());
        }
    }
}

// Rasterize official Lucide SVGs once at startup, including the focus mask.
const PLAYER_ICONS: &[&str] = &[
    "back",
    "rewind",
    "forward",
    "previous",
    "next",
    "play",
    "pause",
    "volume",
    "mute",
    "favorite",
    "favorited",
    "subtitles",
    "audio",
    "square",
    "square-check",
    "volume-low",
    "volume-medium",
];
fn preload_player_icons(ctx: &Context) {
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
        let mask = image::GrayImage::from_raw(
            96,
            96,
            pixmap
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[3])
                .collect(),
        )
        .unwrap();
        let mut padded = image::GrayImage::new(176, 176);
        image::imageops::replace(&mut padded, &mask, 40, 40);
        let spread = image::GrayImage::from_fn(176, 176, |x, y| {
            let mut max = 0;
            for sy in y.saturating_sub(8)..=(y + 8).min(175) {
                for sx in x.saturating_sub(8)..=(x + 8).min(175) {
                    max = max.max(padded.get_pixel(sx, sy).0[0]);
                }
            }
            image::Luma([max])
        });
        let blurred = image::imageops::blur(&spread, 8.);
        for (glow, mask) in [(false, mask), (true, blurred)] {
            let pixels = mask
                .pixels()
                .map(|p| {
                    Color32::from_white_alpha(if glow {
                        (p.0[0] as f32 * 0.7).round() as u8
                    } else {
                        p.0[0]
                    })
                })
                .collect();
            let img = ColorImage {
                size: [mask.width() as usize, mask.height() as usize],
                pixels,
            };
            let texture =
                ctx.load_texture(format!("lucide-{name}-{glow}"), img, TextureOptions::LINEAR);
            ctx.data_mut(|d| d.insert_temp(Id::new(("lucide-player", name, glow)), texture));
        }
    }
    macro_rules! load {
        ($name:literal) => {
            load(
                ctx,
                $name,
                include_str!(concat!("../assets/lucide/", $name, ".svg")),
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
fn draw_player_icon(p: &Painter, center: Pos2, size: f32, name: &str, color: Color32, glow: bool) {
    if !PLAYER_ICONS.contains(&name) {
        return;
    }
    if let Some(texture) = p
        .ctx()
        .data(|d| d.get_temp::<TextureHandle>(Id::new(("lucide-player", name, glow))))
    {
        let size = if glow { size * 176. / 96. } else { size };
        p.image(
            texture.id(),
            Rect::from_center_size(center, Vec2::splat(size)),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            color,
        );
    }
}
fn lucide_player_icon(p: &Painter, center: Pos2, size: f32, name: &str, color: Color32) {
    draw_player_icon(p, center, size, name, color, false);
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
    draw_player_icon(p, center, size, name, white(alpha), true);
}

fn resume_ring(p: &Painter, center: Pos2, radius: f32, item: &Item, alpha: f32) {
    let fraction = item
        .run_time_ticks
        .filter(|v| *v > 0 && item.user_data.playback_position_ticks > 0)
        .map(|duration| item.user_data.playback_position_ticks as f32 / duration as f32)
        .or_else(|| item.user_data.played_percentage.map(|v| v as f32 / 100.))
        .unwrap_or(0.)
        .clamp(0., 1.);
    if fraction <= 0. {
        return;
    }
    p.circle_stroke(center, radius, Stroke::new(1.5_f32, white(alpha * 0.35)));
    let points = (0..=48)
        .map(|i| {
            let angle =
                -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * fraction * i as f32 / 48.;
            center + vec2(angle.cos(), angle.sin()) * radius
        })
        .collect::<Vec<_>>();
    p.add(egui::Shape::line(
        points,
        Stroke::new(2.5_f32, white(alpha)),
    ));
}

fn keyboard_alternates(key: &str) -> Vec<String> {
    let lower = key.to_lowercase();
    let values = match lower.as_str() {
        "q" => "!@",
        "w" => "@#",
        "e" => "#éèêëē€",
        "r" => "$®",
        "t" => "%™",
        "y" => "^ýÿ",
        "u" => "&úùûüū",
        "i" => "*íìîïī",
        "o" => "(óòôöõ",
        "p" => ")π",
        "a" => "[áàâäãå",
        "s" => "]ßśš",
        "d" => "{ðď",
        "f" => "}ƒ",
        "g" => "<ğ",
        "h" => ">ħ",
        "j" => "\\ĵ",
        "k" => "|ķ",
        "l" => "_ł",
        "z" => "+žźż",
        "x" => "=×÷",
        "c" => "/çćč",
        "v" => ":√",
        "b" => ";\\",
        "n" => "!ñń",
        "m" => "?µ",
        "1" => "!¹½",
        "2" => "@²⅔",
        "3" => "#³¾",
        "4" => "$€£¥",
        "5" => "%‰",
        "6" => "^ˆ",
        "7" => "&§",
        "8" => "*×",
        "9" => "([<{",
        "0" => ")]}>°",
        "`" => "~'\"",
        "@" => "#©®™",
        "/" => "\\|",
        "." => ",:;…",
        "!" => "¡",
        "?" => "¿",
        "-" => "_–—",
        "'" => "‘’",
        _ => "",
    };
    values
        .chars()
        .map(|c| {
            if key != lower {
                c.to_uppercase().collect::<String>()
            } else {
                c.to_string()
            }
        })
        .filter(|v| v != key)
        .collect()
}

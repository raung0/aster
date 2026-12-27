mod browse;
mod controls;
mod frame;
pub(crate) mod glow;
mod keyboard;
mod paint;
mod playback;
mod settings;
#[cfg(test)]
mod tests;

use browse::has_constellation;
use frame::scene_scale;
use paint::{
    black, centered, focus_glow, gradient, hit, input_text, keyboard_key, label, row, tex_cover,
    tex_fit, white, GestureFocus,
};
use playback::preload_player_icons;

use crate::{input, jellyfin, motion, platform, player};
use eframe::egui::{self, *};
use jellyfin::{Item, Jellyfin};
use motion::Spring;
use std::{
    collections::{HashMap, HashSet},
    sync::{mpsc, Arc},
};
use web_time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsColumn {
    Language,
    #[cfg(not(target_arch = "wasm32"))]
    Controller,
    Developer,
}

const DEVELOPER_SETTINGS_INDEX: usize = if cfg!(target_arch = "wasm32") { 8 } else { 9 };

const MENU_FONT_SIZE: f32 = 46.;
const MENU_ROW_HEIGHT: f32 = 65.;
const MAX_ZOOM: f32 = 1.25;

type JResult<T> = Result<T, String>;
enum Reply {
    #[cfg(target_arch = "wasm32")]
    ConfiguredServer(Option<String>),
    Login(JResult<(Jellyfin, Vec<Item>)>),
    Items(u64, JResult<(Vec<Item>, Vec<usize>)>),
    WarmLibrary(u64, String, JResult<Vec<Item>>),
    Episodes(String, JResult<Vec<Item>>),
    Seasons(String, JResult<Vec<Item>>),
    Trailer(String, JResult<Vec<Item>>),
    Image(String, JResult<ColorImage>),
    Notice(JResult<()>),
    ScrubPreview(u64, i64, JResult<ColorImage>),
    ResumeItems(u64, JResult<Vec<Item>>),
    Playlists(u64, JResult<Vec<Item>>),
}
struct ResumeArtwork {
    texture: TextureHandle,
    row: f32,
}

struct ImageJob {
    api: Jellyfin,
    key: String,
    id: String,
    kind: String,
    width: u32,
    tag: String,
    soften_background: bool,
}
impl ImageJob {
    async fn run(self) -> Reply {
        let Self {
            api,
            key,
            id,
            kind,
            width,
            tag,
            soften_background,
        } = self;
        Reply::Image(
            key,
            api.image(&id, &kind, width, &tag).await.map(|img| {
                // Soften the fallback when the source has too few pixels for a landscape crop.
                let effective_width = (img.width() as f32).min(img.height() as f32 * 16. / 9.);
                let img = if soften_background && effective_width < 1600. {
                    image::imageops::fast_blur(&img, (effective_width * 0.003).max(1.))
                } else {
                    img
                };
                ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                )
            }),
        )
    }
}

const MENU_SUBMENUS: [(Page, &str); 2] = [
    (Page::Settings, "settings"),
    (Page::ContinueWatching, "continue watching"),
];

impl Page {
    fn is_menu_submenu(self) -> bool {
        matches!(self, Self::Settings | Self::ContinueWatching)
    }
}

type PlaybackReport = (Jellyfin, Item, &'static str, f64, bool);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Login,
    Menu,
    Grid,
    Detail,
    Overview,
    Filter,
    Settings,
    ContinueWatching,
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
    #[cfg(not(target_arch = "wasm32"))]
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
    #[cfg(not(target_arch = "wasm32"))]
    Controller,
    Developer,
    KeyboardTest,
    TrailerToggle,
    InvertGridPan,
    ReadMore,
    Zoom(f32),
    None,
}
type TrackPopup = (bool, usize, Vec<(String, String, bool)>);

#[derive(Clone, Copy, PartialEq, Eq)]
enum LanguageChild {
    Add,
    Remove,
}

#[derive(Clone, Copy)]
struct OverviewMenu {
    browsing: bool,
    season: Option<i32>,
    offset: usize,
    focus: Option<Id>,
}

pub(crate) struct App {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) phone: Option<crate::phone::Controller>,
    #[cfg(not(target_arch = "wasm32"))]
    controller_urls: Vec<String>,
    controller_open: bool,
    developer_open: bool,
    settings_column_kind: SettingsColumn,
    #[cfg(not(target_arch = "wasm32"))]
    controller_selected: usize,
    #[cfg(not(target_arch = "wasm32"))]
    controller_qr: Option<(usize, TextureHandle)>,
    #[cfg(not(target_arch = "wasm32"))]
    controller_qr_slide: Spring,
    #[cfg(target_arch = "wasm32")]
    pub(crate) pointer_lock: Option<crate::web_pointer::PointerLock>,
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
    warm_libraries: HashMap<String, Arc<[Item]>>,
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
    menu_submenu_page: Page,
    resume_items: Vec<Item>,
    resume_index: usize,
    resume_scroll: Spring,
    resume_loading: bool,
    resume_failed: bool,
    resume_art: Option<ResumeArtwork>,
    resume_art_previous: Option<ResumeArtwork>,
    resume_art_since: f32,
    quit_open: bool,
    quit_index: usize,
    quit_slide: Spring,
    quit_scroll: Spring,
    quit_swipe: Option<f32>,
    detail_index: usize,
    detail_selections: HashMap<String, usize>,
    list_offset: usize,
    favorite_only: bool,
    genre: Option<String>,
    expanded: bool,
    x: Spring,
    y: Spring,
    zoom: Spring,
    detail_zoom: Spring,
    detail: Spring,
    overview: Spring,
    overview_menu_slide: Spring,
    overview_menu_outgoing: Option<(OverviewMenu, bool)>,
    overview_menu_history: Vec<OverviewMenu>,
    overview_menu_focus: Option<Id>,
    overview_forward_targets: Vec<(Id, Option<i32>)>,
    overview_menu_drag: Option<bool>,
    overview_back_queued: bool,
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
    back_visual_swipe: bool,
    back_commit: Option<(bool, f32)>,
    outgoing_back: Option<(bool, f32)>,
    parent_scenes: Vec<(Page, Vec<epaint::ClippedShape>, Vec<TextureHandle>)>,
    page_scale: Spring,
    menu_submenu_slide: Spring,
    menu_scroll: Spring,
    settings_scroll: Spring,
    settings_selection: Option<Id>,
    language_menu: Option<bool>,
    language_child: Option<LanguageChild>,
    language_index: usize,
    language_focus: [usize; 2],
    language_scroll: Spring,
    language_parent_scroll: Spring,
    language_slide: Spring,
    language_child_slide: Spring,
    menu_submenu_y: Spring,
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
    #[cfg(target_arch = "wasm32")]
    context: Context,
    last: Instant,
    #[cfg(not(target_arch = "wasm32"))]
    cursor_retry_at: Instant,
    #[cfg(not(target_arch = "wasm32"))]
    cursor_focused: bool,
    clock: f32,
    title_marquee_started: f32,
    tx: mpsc::Sender<Reply>,
    rx: mpsc::Receiver<Reply>,
    #[cfg(not(target_arch = "wasm32"))]
    image_tx: crossbeam_channel::Sender<ImageJob>,
    #[cfg(not(target_arch = "wasm32"))]
    report_tx: mpsc::Sender<PlaybackReport>,
    #[cfg(target_arch = "wasm32")]
    reports: std::rc::Rc<std::cell::RefCell<std::collections::VecDeque<PlaybackReport>>>,
    textures: HashMap<String, (TextureHandle, f32)>,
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
    pub(crate) fn new(context: &Context) -> Self {
        let icon_context = context.clone();
        platform::background(move || {
            preload_player_icons(&icon_context);
            icon_context.request_repaint();
        });
        let (tx, rx) = mpsc::channel();
        #[cfg(not(target_arch = "wasm32"))]
        let image_tx = {
            let (send, receive) = crossbeam_channel::unbounded::<ImageJob>();
            for _ in 0..4 {
                let tx = tx.clone();
                let rx = receive.clone();
                let ctx = context.clone();
                std::thread::spawn(move || {
                    while let Ok(job) = rx.recv() {
                        let _ = tx.send(platform::run_io(job.run()));
                        ctx.request_repaint();
                    }
                });
            }
            send
        };
        #[cfg(not(target_arch = "wasm32"))]
        let report_tx = {
            let (send, receive) = mpsc::channel::<PlaybackReport>();
            let tx = tx.clone();
            let context = context.clone();
            std::thread::spawn(move || {
                while let Ok((api, item, event, position, paused)) = receive.recv() {
                    let result = platform::run_io(api.report(event, &item, position, paused));
                    let _ = tx.send(Reply::Notice(result));
                    context.request_repaint();
                }
            });
            send
        };
        let mut visuals = Visuals::dark();
        visuals.panel_fill = Color32::BLACK;
        visuals.window_fill = Color32::BLACK;
        context.set_visuals(visuals);
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            phone: None,
            #[cfg(not(target_arch = "wasm32"))]
            controller_urls: Vec::new(),
            controller_open: false,
            developer_open: false,
            settings_column_kind: SettingsColumn::Language,
            #[cfg(not(target_arch = "wasm32"))]
            controller_selected: 0,
            #[cfg(not(target_arch = "wasm32"))]
            controller_qr: None,
            #[cfg(not(target_arch = "wasm32"))]
            controller_qr_slide: Spring::new(0.),
            page: Page::Login,
            filter: Filter::Search,
            filter_from: Page::Grid,
            #[cfg(target_arch = "wasm32")]
            pointer_lock: None,
            #[cfg(target_arch = "wasm32")]
            field: Field::Username,
            #[cfg(not(target_arch = "wasm32"))]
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
            #[cfg(target_arch = "wasm32")]
            server: String::new(),
            #[cfg(not(target_arch = "wasm32"))]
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
            menu_submenu_page: Page::Settings,
            resume_items: Vec::new(),
            resume_index: 0,
            resume_scroll: Spring::new(0.),
            resume_loading: false,
            resume_failed: false,
            resume_art: None,
            resume_art_previous: None,
            resume_art_since: 0.,
            quit_open: false,
            quit_index: 1,
            quit_slide: Spring::new(0.),
            quit_scroll: Spring::new(1.),
            quit_swipe: None,
            detail_index: 0,
            detail_selections: HashMap::new(),
            list_offset: 0,
            favorite_only: false,
            genre: None,
            expanded: false,
            x: Spring::new(0.),
            y: Spring::new(0.),
            zoom: Spring::new(1.),
            detail_zoom: Spring::new(MAX_ZOOM),
            detail: Spring::new(0.),
            overview: Spring::new(0.),
            overview_menu_slide: Spring::new(1.),
            overview_menu_outgoing: None,
            overview_menu_history: Vec::new(),
            overview_menu_focus: None,
            overview_forward_targets: Vec::new(),
            overview_menu_drag: None,
            overview_back_queued: false,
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
            back_visual_swipe: false,
            back_commit: None,
            outgoing_back: None,
            parent_scenes: Vec::new(),
            page_scale: Spring::new(1.),
            menu_submenu_slide: Spring::new(0.),
            menu_scroll: Spring::new(0.),
            settings_scroll: Spring::new(1.),
            settings_selection: None,
            language_menu: None,
            language_child: None,
            language_index: 0,
            language_focus: [0; 2],
            language_scroll: Spring::new(0.),
            language_parent_scroll: Spring::new(0.),
            language_slide: Spring::new(0.),
            language_child_slide: Spring::new(0.),
            menu_submenu_y: Spring::new(1.),
            language_exit_rows: Vec::new(),
            language_child_exit_rows: Vec::new(),
            language_exit_index: 0,
            language_child_exit_index: 0,
            language_child_exit_scroll: 0.,
            language_hold: None,
            language_drag: false,
            language_delta: 0.,
            language_priorities: platform::load("language-priorities.json").unwrap_or_default(),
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
            #[cfg(target_arch = "wasm32")]
            context: context.clone(),
            last: Instant::now(),
            #[cfg(not(target_arch = "wasm32"))]
            cursor_retry_at: Instant::now(),
            #[cfg(not(target_arch = "wasm32"))]
            cursor_focused: false,
            clock: 0.,
            title_marquee_started: 0.,
            tx,
            rx,
            #[cfg(not(target_arch = "wasm32"))]
            image_tx,
            #[cfg(not(target_arch = "wasm32"))]
            report_tx,
            #[cfg(target_arch = "wasm32")]
            reports: Default::default(),
            textures: HashMap::new(),
            pending: HashSet::new(),
            failed: HashSet::new(),
            player: None,
            playback_item: None,
            from_player: Page::Grid,
            autoplay_trailer: true,
            invert_grid_pan: platform::load("grid-pan.json").unwrap_or(false),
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
    #[cfg(not(target_arch = "wasm32"))]
    fn job(&self, ctx: &Context, task: impl std::future::Future<Output = Reply> + Send + 'static) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(platform::run_io(task));
            ctx.request_repaint();
        });
    }

    #[cfg(target_arch = "wasm32")]
    fn job(&self, ctx: &Context, task: impl std::future::Future<Output = Reply> + 'static) {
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
            self.busy = true;
            self.job(ctx, async move {
                Reply::Login(
                    async {
                        let api = Jellyfin::restore(saved)?;
                        let libraries = api.libraries().await?;
                        Ok((api, libraries))
                    }
                    .await,
                )
            });
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn restore_session(&mut self, ctx: &Context) {
        self.busy = true;
        self.job(ctx, async {
            Reply::ConfiguredServer(platform::configured_server().await)
        });
    }

    fn login(&mut self, ctx: &Context) {
        if self.busy {
            return;
        }
        #[cfg(target_arch = "wasm32")]
        if self.server.is_empty() {
            self.notify("Jellyfin server is missing from url.txt");
            return;
        }
        self.busy = true;
        let s = self.server.clone();
        let u = self.username.clone();
        let p = self.password.clone();
        self.job(ctx, async move {
            Reply::Login(
                async {
                    let api = Jellyfin::connect(&s, &u, &p).await?;
                    let libraries = api.libraries().await?;
                    Ok((api, libraries))
                }
                .await,
            )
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
            if let Some(items) = parent.as_ref().and_then(|key| self.warm_libraries.get(key)) {
                self.items = items.to_vec();
                self.rebuild();
                self.restore_grid();
            }
            self.job(ctx, async move {
                Reply::Items(
                    id,
                    api.collection(parent.as_deref(), &types)
                        .await
                        .map(|items| {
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
    fn focus(&mut self, i: usize) {
        if i >= self.visible.len() {
            return;
        }
        let (x, y) = motion::nearest(i, self.visible.len(), self.x.value, self.y.value);
        self.x.target = x;
        self.y.target = y;
        self.pending_open = Some(i);
    }
    fn open(&mut self, ctx: &Context, i: usize) {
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

    fn prepare_detail_zoom(&mut self) {
        if self.detail.value <= 0.001 {
            self.detail_zoom.set(MAX_ZOOM);
        } else {
            self.detail_zoom.target = MAX_ZOOM;
        }
    }

    fn rendered_grid_zoom(&self) -> f32 {
        egui::lerp(
            self.zoom.value..=self.detail_zoom.value,
            self.detail.value.clamp(0., 1.),
        )
        .clamp(0.32, MAX_ZOOM)
    }
    fn load_trailer(&mut self, ctx: &Context) {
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
    fn back(&mut self, ctx: &Context) {
        if self.keyboard {
            self.keyboard = false;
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
                if self.scrub_active {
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
                if self
                    .overview_menu_outgoing
                    .is_some_and(|(_, forward)| !forward)
                {
                    self.overview_back_queued = true;
                    self.back_commit = None;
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
            Page::Login => {}
        }
    }
    fn menu_submenu_at(&self, index: usize) -> Option<Page> {
        MENU_SUBMENUS
            .get(index.checked_sub(self.libraries.len())?)
            .map(|&(page, _)| page)
    }
    fn refresh_resume_items(&mut self, ctx: &Context) {
        if let Some(api) = self.session.clone().filter(|_| !self.resume_loading) {
            self.resume_loading = true;
            self.resume_failed = false;
            let generation = self.image_generation;
            self.job(ctx, async move {
                Reply::ResumeItems(generation, api.resume_items().await)
            });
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
            self.job(ctx, async move {
                Reply::WarmLibrary(
                    generation,
                    lib_id.clone(),
                    api.collection(Some(&lib_id), "").await,
                )
            });
        }
        if self.pending.len() >= 12 {
            return;
        }
        if let Some(items) = self.warm_libraries.get(&lib.id).cloned() {
            let count = items.len().min(64);
            let center = self
                .grid_positions
                .get(&lib.id)
                .and_then(|(id, _, _)| items.iter().position(|item| &item.id == id))
                .unwrap_or(0);
            for offset in 0..count {
                if self.pending.len() >= 12 {
                    break;
                }
                let index = (center + items.len() + offset - count / 2) % items.len();
                self.image(&items[index], "Primary");
            }
        }
    }
    fn image(&mut self, item: &Item, kind: &str) -> Option<TextureHandle> {
        self.image_with_loading(item, kind).0
    }

    fn image_with_loading(&mut self, item: &Item, kind: &str) -> (Option<TextureHandle>, bool) {
        if kind == "Primary"
            && !item.has_primary()
            && item.kind != "Episode"
            && item.kind != "Audio"
        {
            return (None, false);
        }
        let inherited = kind == "ResumeParentBackdrop";
        let (kind, width, soften_background) = match kind {
            "Preview" => ("Primary", 1920, false),
            "Backdrop" => ("Backdrop", 1920, false),
            "Logo" => ("Logo", 640, false),
            "ResumeBackdrop" | "ResumeParentBackdrop" => ("Backdrop", 2560, true),
            "ResumePrimary" => ("Primary", 2560, true),
            _ => (kind, 320, false),
        };
        let (id, tag) = if inherited {
            let Some(id) = item
                .parent_backdrop_item_id
                .as_deref()
                .or(item.series_id.as_deref())
            else {
                return (None, false);
            };
            (id, item.parent_backdrop_image_tags.first())
        } else if kind == "Backdrop" {
            (item.id.as_str(), item.backdrop_image_tags.first())
        } else {
            (item.id.as_str(), item.image_tags.get(kind))
        };
        let tag = tag.cloned().unwrap_or_default();
        let key = format!("{}:{id}:{kind}:{width}:{tag}", self.image_generation);
        if let Some((texture, last_used)) = self.textures.get_mut(&key) {
            *last_used = self.clock;
            return (Some(texture.clone()), false);
        }
        if self.failed.contains(&key) {
            return (None, false);
        }
        if self.pending.contains(&key) || self.pending.len() >= 48 {
            return (None, self.session.is_some());
        }
        if let Some(api) = self.session.clone() {
            self.pending.insert(key.clone());
            let job = ImageJob {
                api,
                key,
                id: id.into(),
                kind: kind.into(),
                width,
                tag,
                soften_background,
            };
            #[cfg(not(target_arch = "wasm32"))]
            let _ = self.image_tx.send(job);
            #[cfg(target_arch = "wasm32")]
            self.job(&self.context, job.run());
            return (None, true);
        }
        (None, false)
    }
    fn replies(&mut self, ctx: &Context) {
        // Keep bursts of decoded artwork from monopolizing the UI frame.
        let started = Instant::now();
        let mut uploaded = false;
        while !uploaded && started.elapsed().as_millis() < 3 {
            let Ok(reply) = self.rx.try_recv() else { break };
            match reply {
                #[cfg(target_arch = "wasm32")]
                Reply::ConfiguredServer(server) => {
                    self.busy = false;
                    if let Some(server) = server {
                        self.server = server;
                        if let Some(saved) = jellyfin::SavedSession::load() {
                            self.username = saved.username.clone();
                            if saved.server.trim_end_matches('/')
                                == self.server.trim_end_matches('/')
                            {
                                self.busy = true;
                                self.job(ctx, async move {
                                    Reply::Login(
                                        async {
                                            let api = Jellyfin::restore(saved)?;
                                            let libraries = api.libraries().await?;
                                            Ok((api, libraries))
                                        }
                                        .await,
                                    )
                                });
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
                            self.job(ctx, async move {
                                Reply::Playlists(generation, a.collection(None, "Playlist").await)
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
                Reply::ResumeItems(generation, result) if generation == self.image_generation => {
                    self.resume_loading = false;
                    match result {
                        Ok(items) => {
                            let selected = self.resume_items.get(self.resume_index);
                            let index = selected
                                .and_then(|item| items.iter().position(|next| next.id == item.id))
                                .unwrap_or_else(|| {
                                    self.resume_index.min(items.len().saturating_sub(1))
                                });
                            self.resume_items = items;
                            self.resume_index = index;
                            self.resume_scroll.set(index as f32);
                        }
                        Err(_) => self.resume_failed = true,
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
                                    .textures
                                    .iter()
                                    .min_by(|(_, (_, a)), (_, (_, b))| a.total_cmp(b))
                                    .map(|(k, _)| k.clone())
                                {
                                    self.textures.remove(&k);
                                }
                            }
                            let texture = ctx.load_texture(&key, color, TextureOptions::LINEAR);
                            self.textures.insert(key, (texture, self.clock));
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
        if uploaded || started.elapsed().as_millis() >= 3 {
            ctx.request_repaint();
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
    fn update_item(&mut self, changed: Item) {
        for i in self.items.iter_mut().chain(self.selected.iter_mut()) {
            if i.id == changed.id {
                *i = changed.clone();
            }
        }
    }
    fn action(&mut self, ctx: &Context, a: Action) {
        if !matches!(a, Action::None) {
            ctx.request_repaint();
        }
        match a {
            Action::None => {}
            Action::Back => self.back(ctx),
            Action::Login => self.login(ctx),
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
                self.focus(i);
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
                    self.job(ctx, async move { Reply::Notice(api.logout().await) });
                }
                self.items.clear();
                self.visible.clear();
                self.filter_cards.clear();
                self.filter_from_cards.clear();
                self.libraries.clear();
                self.resume_items.clear();
                self.resume_index = 0;
                self.resume_scroll.set(0.);
                self.resume_loading = false;
                self.resume_failed = false;
                self.resume_art = None;
                self.resume_art_previous = None;
                self.playlists.clear();
                self.image_generation += 1;
                self.warm_libraries.clear();
                self.warm_requested.clear();
                self.pending.clear();
                self.selected = None;
                self.stack.clear();
                self.grid_key = None;
                self.grid_positions.clear();
                self.detail_selections.clear();
                self.textures.clear();
                self.failed.clear();
                self.page = Page::Login;
                self.keyboard = true;
            }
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
            Action::Zoom(z) => self.zoom.target = (self.zoom.target * z).clamp(0.32, MAX_ZOOM),
        }
    }

    fn overview_menu(&self, ctx: &Context) -> OverviewMenu {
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

    fn slide_overview_menu(&mut self, ctx: &Context, next: OverviewMenu, forward: bool) {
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
}

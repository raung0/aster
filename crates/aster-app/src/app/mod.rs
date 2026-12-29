//! Application state and page orchestration for the native and web clients.

mod artwork;
mod browse;
mod controls;
mod frame;
pub(crate) mod glow;
mod keyboard;
mod library;
mod menu;
mod navigation;
mod overview;
mod paint;
mod playback;
mod search;
mod session;
mod settings;

use artwork::Artwork;
use frame::{scene_scale, TransitionScenes};
use keyboard::KeyboardState;
use library::{GridPosition, LibraryPage};
use menu::{has_constellation, ResumeShelf};
use paint::{
    black, centered, focus_glow, gradient, hit, input_text, keyboard_key, label, row, tex_cover,
    tex_fit, white, GestureFocus,
};
use playback::{preload_player_icons, ScrubState};
use session::{JResult, Reply};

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

struct ResumeArtwork {
    texture: TextureHandle,
    row: f32,
}

/// Active quick connect login: server client, pending request, and display state.
struct QuickConnectLogin {
    api: Jellyfin,
    secret: String,
    code: String,
    url: String,
    qr: Option<TextureHandle>,
    started_at: f32,
    poll_at: f32,
    polling: bool,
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
    #[cfg(any(not(target_arch = "wasm32"), feature = "webos"))]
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
    QuickConnect,
    Logout,
    ToggleFull,
    Quit,
    Season(Option<i32>),
    ItemFlag(Item, ItemFlag),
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

#[derive(Clone, Copy)]
enum ItemFlag {
    Favorite,
    Watched,
}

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

/// Persistent UI, navigation, session, and playback state for the application.
pub(crate) struct App {
    scenes: TransitionScenes,
    scrub: ScrubState,
    resume: ResumeShelf,
    keyboard_state: KeyboardState,

    // Platform-specific controls and settings overlays.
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

    // Authentication and library data.
    page: Page,
    filter: Filter,
    filter_from: Page,
    server: String,
    username: String,
    password: String,
    query: String,
    session: Option<Jellyfin>,
    // Active quick connect login, shown on the login page.
    quick_connect: Option<QuickConnectLogin>,
    libraries: Vec<Item>,
    warm_libraries: HashMap<String, Arc<[Item]>>,
    warm_requested: HashSet<String>,
    pending_flags: HashSet<String>,
    forward_preview: Spring,
    forward_drag: bool,
    playlists: Vec<Item>,
    image_generation: u64,
    items: Vec<Item>,
    visible: Vec<usize>,
    filter_cards: Vec<(Item, Rect, f32)>,
    filter_from_cards: Vec<(Item, Rect, f32)>,
    filter_started: f32,

    // Library navigation and grid selection.
    library_history: Vec<LibraryPage>,
    grid_key: Option<String>,
    grid_positions: HashMap<String, GridPosition>,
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

    // Animated page, grid, sheet, and menu transitions.
    x: Spring,
    y: Spring,
    zoom: Spring,
    detail_zoom: Spring,
    detail: Spring,
    overview: Spring,
    overview_menu_slide: Spring,
    overview_menu_outgoing: Option<(OverviewMenu, bool)>,
    overview_row_press: Option<(Id, f64, bool)>,
    overview_row_menu: Option<(Id, String, usize)>,
    overview_row_menu_outgoing: Option<(Id, String, usize)>,
    overview_row_slide: Spring,
    overview_row_targets: Vec<(Id, String, usize)>,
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
    page_scale: Spring,
    menu_submenu_slide: Spring,
    menu_scroll: Spring,
    settings_scroll: Spring,
    settings_selection: Option<Id>,

    // Language editor state, including retained focus and slide transitions.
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
    languages: Vec<jellyfin::Language>,
    page_forward: bool,

    // Player controls and current playback session.
    playback_pan: Vec2,
    playback_axis: Option<bool>,
    player_focus: usize,
    track_popup: Option<TrackPopup>,
    volume_active: bool,

    // Platform runtime, async requests, artwork, and player resources.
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
    report_tx: mpsc::Sender<PlaybackReport>,
    #[cfg(target_arch = "wasm32")]
    reports: std::rc::Rc<std::cell::RefCell<std::collections::VecDeque<PlaybackReport>>>,
    artwork: Artwork,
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
    /// Create a fresh application state and start background resource workers.
    pub(crate) fn new(context: &Context) -> Self {
        let icon_context = context.clone();
        platform::background(move || {
            preload_player_icons(&icon_context);
            icon_context.request_repaint();
        });
        let (tx, rx) = mpsc::channel();
        let artwork = Artwork::new(context, &tx);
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
            scenes: TransitionScenes::default(),
            scrub: ScrubState::default(),
            resume: ResumeShelf::default(),
            keyboard_state: KeyboardState::default(),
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
            #[cfg(all(target_arch = "wasm32", not(feature = "webos")))]
            server: String::new(),
            #[cfg(any(not(target_arch = "wasm32"), feature = "webos"))]
            server: "http://".into(),
            username: String::new(),
            password: String::new(),
            query: String::new(),
            session: None,
            quick_connect: None,
            libraries: vec![],
            warm_libraries: HashMap::new(),
            warm_requested: HashSet::new(),
            forward_preview: Spring::new(0.),
            forward_drag: false,
            playlists: vec![],
            image_generation: 0,
            pending_flags: HashSet::new(),
            items: vec![],
            visible: vec![],
            filter_cards: vec![],
            filter_from_cards: vec![],
            filter_started: -10.,
            library_history: Vec::new(),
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
            overview_row_press: None,
            overview_row_menu: None,
            overview_row_menu_outgoing: None,
            overview_row_slide: Spring::new(0.),
            overview_row_targets: Vec::new(),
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
            languages: Vec::new(),
            page_forward: true,
            playback_pan: Vec2::ZERO,
            playback_axis: None,
            player_focus: 2,
            track_popup: None,
            volume_active: false,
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
            report_tx,
            #[cfg(target_arch = "wasm32")]
            reports: Default::default(),
            artwork,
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
}

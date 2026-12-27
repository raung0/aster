//! Runtime-loaded libmpv, software render API -> egui/wgpu compositing.
//! No platform-specific child window, so the video and UI share one fullscreen surface.
use eframe::egui;
use libloading::Library;
use std::{
    ffi::{c_char, c_int, c_void, CString},
    ptr,
};

// These layouts and function signatures mirror the libmpv C render API.
#[repr(C)]
struct Param {
    kind: c_int,
    data: *mut c_void,
}
#[repr(C)]
struct Event {
    id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}
#[repr(C)]
struct EndFile {
    reason: c_int,
    error: c_int,
}
type Handle = *mut c_void;
type Create = unsafe extern "C" fn() -> Handle;
type Init = unsafe extern "C" fn(Handle) -> c_int;
type Destroy = unsafe extern "C" fn(Handle);
type OptionString = unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int;
type AsyncCommand = unsafe extern "C" fn(Handle, u64, *const *const c_char) -> c_int;
type Property = unsafe extern "C" fn(Handle, *const c_char, c_int, *mut c_void) -> c_int;
type WaitEvent = unsafe extern "C" fn(Handle, f64) -> *const Event;
type RenderCreate = unsafe extern "C" fn(*mut Handle, Handle, *mut Param) -> c_int;
type Render = unsafe extern "C" fn(Handle, *mut Param) -> c_int;
type Update = unsafe extern "C" fn(Handle) -> u64;
type Free = unsafe extern "C" fn(Handle);
struct Api {
    _lib: Library,
    free_string: unsafe extern "C" fn(*mut c_void),
    create: Create,
    init: Init,
    destroy: Destroy,
    option: OptionString,
    command_async: AsyncCommand,
    property: Property,
    wait: WaitEvent,
    render_create: RenderCreate,
    render: Render,
    update: Update,
    free: Free,
}

impl Api {
    // Resolve every required symbol before constructing a Core so the worker
    // never starts with a partially usable libmpv API table.
    unsafe fn open() -> Result<Self, String> {
        let defaults = [
            "libmpv.so.2",
            "libmpv.so.1",
            "libmpv.2.dylib",
            "libmpv.dylib",
            "mpv-2.dll",
            "libmpv-2.dll",
            "mpv-1.dll",
        ];
        let names: Vec<std::ffi::OsString> =
            if let Some(path) = std::env::var_os("ASTER_MPV_LIBRARY") {
                vec![path]
            } else {
                defaults.into_iter().map(Into::into).collect()
            };
        let mut last = String::new();
        for name in names {
            let lib = match Library::new(name) {
                Ok(x) => x,
                Err(e) => {
                    last = e.to_string();
                    continue;
                }
            };
            macro_rules! sym {
                ($name:literal,$t:ty) => {
                    *lib.get::<$t>(concat!($name, "\0").as_bytes())
                        .map_err(|e| e.to_string())?
                };
            }
            return Ok(Self {
                create: sym!("mpv_create", Create),
                init: sym!("mpv_initialize", Init),
                destroy: sym!("mpv_terminate_destroy", Destroy),
                option: sym!("mpv_set_option_string", OptionString),
                command_async: sym!("mpv_command_async", AsyncCommand),
                property: sym!("mpv_get_property", Property),
                wait: sym!("mpv_wait_event", WaitEvent),
                render_create: sym!("mpv_render_context_create", RenderCreate),
                render: sym!("mpv_render_context_render", Render),
                update: sym!("mpv_render_context_update", Update),
                free: sym!("mpv_render_context_free", Free),
                free_string: sym!("mpv_free", unsafe extern "C" fn(*mut c_void)),
                _lib: lib,
            });
        }
        Err(format!("libmpv not found. Install libmpv 0.35+ ({last})"))
    }
}

/// Owns the mpv handles and software-render buffer on the player worker.
struct Core {
    api: Api,
    handle: Handle,
    render: Handle,
    pub texture: Option<egui::TextureHandle>,
    buffer: Vec<u8>,
    size: [usize; 2],
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub loaded: bool,
    pub ended: bool,
    pub error: Option<String>,
    seek_on_load: Option<f64>,
    opening: bool,
    last_poll: std::time::Instant,
    max_height: f64,
    #[cfg(target_os = "macos")]
    display_assertion: Option<u32>,
}
impl Core {
    // Core and all libmpv handles stay on the worker thread for their lifetime.
    pub fn new(volume: f64) -> Result<Self, String> {
        unsafe {
            let api = Api::open()?;
            let handle = (api.create)();
            if handle.is_null() {
                return Err("mpv_create failed".into());
            }
            for (k, v) in [
                ("vo", "libmpv"),
                ("terminal", "no"),
                ("config", "no"),
                ("osc", "no"),
                ("input-default-bindings", "no"),
                ("hwdec", "auto-copy"),
                ("keep-open", "no"),
                ("stop-screensaver", "yes"),
                ("volume", &volume.to_string()),
            ] {
                let k = CString::new(k).unwrap();
                let v = CString::new(v).unwrap();
                (api.option)(handle, k.as_ptr(), v.as_ptr());
            }
            if (api.init)(handle) < 0 {
                (api.destroy)(handle);
                return Err("mpv initialization failed".into());
            }
            let mut render = ptr::null_mut();
            let mut params = [
                Param {
                    kind: 1,
                    data: c"sw".as_ptr() as *mut c_void,
                },
                Param {
                    kind: 0,
                    data: ptr::null_mut(),
                },
            ];
            if (api.render_create)(&mut render, handle, params.as_mut_ptr()) < 0 {
                (api.destroy)(handle);
                return Err("libmpv software render API unavailable; install a newer build".into());
            }
            Ok(Self {
                api,
                handle,
                render,
                texture: None,
                buffer: Vec::new(),
                size: [0, 0],
                position: 0.,
                duration: 0.,
                paused: false,
                loaded: false,
                ended: false,
                error: None,
                seek_on_load: None,
                opening: false,
                last_poll: std::time::Instant::now(),
                max_height: std::env::var("ASTER_VIDEO_MAX_HEIGHT")
                    .ok()
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|value| (360. ..=2160.).contains(value))
                    .unwrap_or(720.),
                #[cfg(target_os = "macos")]
                display_assertion: None,
            })
        }
    }
    /// Queue a command for libmpv, rejecting arguments that contain NUL bytes.
    pub fn cmd(&self, args: &[&str]) -> Result<(), String> {
        let strings = args
            .iter()
            .map(|s| CString::new(*s).map_err(|_| "Invalid mpv argument".to_owned()))
            .collect::<Result<Vec<_>, _>>()?;
        let mut raw = strings.iter().map(|s| s.as_ptr()).collect::<Vec<_>>();
        raw.push(ptr::null());
        let code = unsafe { (self.api.command_async)(self.handle, 0, raw.as_ptr()) };
        if code < 0 {
            Err(format!("mpv command failed ({code})"))
        } else {
            Ok(())
        }
    }
    /// Stop the previous stream and begin loading a new direct-play URL.
    pub fn load(&mut self, url: &str, start: f64, trailer: bool) -> Result<(), String> {
        // Discard pending events from the previous stream before accepting a new one.
        self.cmd(&["stop"])?;
        self.poll_events();
        self.texture = None;
        self.loaded = false;
        self.ended = false;
        self.error = None;
        self.position = 0.;
        self.duration = 0.;
        self.opening = true;
        self.seek_on_load = Some(start);
        self.cmd(&["set", "mute", if trailer { "yes" } else { "no" }])?;
        self.cmd(&["set", "pause", "no"])?;
        let result = self.cmd(&["loadfile", url, "replace"]);
        if result.is_err() {
            self.opening = false;
            self.seek_on_load = None;
        }
        result
    }

    fn keep_display_awake(&mut self, awake: bool) {
        #[cfg(target_os = "macos")]
        {
            use std::ffi::c_void;
            #[link(name = "IOKit", kind = "framework")]
            extern "C" {
                fn IOPMAssertionCreateWithName(
                    kind: *const c_void,
                    level: u32,
                    name: *const c_void,
                    id: *mut u32,
                ) -> i32;
                fn IOPMAssertionRelease(id: u32) -> i32;
            }
            #[link(name = "CoreFoundation", kind = "framework")]
            extern "C" {
                fn CFStringCreateWithCString(
                    allocator: *const c_void,
                    text: *const std::ffi::c_char,
                    encoding: u32,
                ) -> *const c_void;
                fn CFRelease(value: *const c_void);
            }
            unsafe {
                if awake && self.display_assertion.is_none() {
                    let kind = CFStringCreateWithCString(
                        ptr::null(),
                        c"PreventUserIdleDisplaySleep".as_ptr().cast(),
                        0x08000100,
                    );
                    let name = CFStringCreateWithCString(
                        ptr::null(),
                        c"aster media playback".as_ptr().cast(),
                        0x08000100,
                    );
                    let mut id = 0;
                    if !kind.is_null()
                        && !name.is_null()
                        && IOPMAssertionCreateWithName(kind, 255, name, &mut id) == 0
                    {
                        self.display_assertion = Some(id);
                    }
                    if !kind.is_null() {
                        CFRelease(kind);
                    }
                    if !name.is_null() {
                        CFRelease(name);
                    }
                } else if !awake {
                    if let Some(id) = self.display_assertion.take() {
                        IOPMAssertionRelease(id);
                    }
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = awake;
    }
    /// Stop playback and release display-awake state and the current texture.
    pub fn stop(&mut self) {
        self.keep_display_awake(false);
        self.opening = false;
        let _ = self.cmd(&["stop"]);
        self.texture = None;
        self.loaded = false;
        self.ended = false;
    }

    pub fn seek(&mut self, sec: f64) {
        let _ = self.cmd(&["seek", &sec.max(0.).to_string(), "absolute+exact"]);
    }

    fn string(&self, name: &str) -> Option<String> {
        let name = CString::new(name).ok()?;
        let mut value: *mut c_char = ptr::null_mut();
        unsafe {
            if (self.api.property)(
                self.handle,
                name.as_ptr(),
                1,
                &mut value as *mut _ as *mut c_void,
            ) < 0
                || value.is_null()
            {
                return None;
            }
            let result = std::ffi::CStr::from_ptr(value)
                .to_string_lossy()
                .into_owned();
            (self.api.free_string)(value as *mut c_void);
            Some(result)
        }
    }

    pub fn track_language(&self, subtitles: bool, id: &str) -> Option<String> {
        if id == "no" {
            return Some("no".into());
        }
        let kind = if subtitles { "sub" } else { "audio" };
        for i in 0..self.number("track-list/count").unwrap_or(0.) as usize {
            let base = format!("track-list/{i}");
            if self.string(&format!("{base}/type")).as_deref() == Some(kind)
                && self.string(&format!("{base}/id")).as_deref() == Some(id)
            {
                return self
                    .string(&format!("{base}/lang"))
                    .filter(|s| !s.is_empty() && s != "und");
            }
        }
        None
    }

    pub fn tracks(&self, subtitles: bool) -> Tracks {
        let kind = if subtitles { "sub" } else { "audio" };
        let current = self
            .string(if subtitles { "sid" } else { "aid" })
            .unwrap_or_default();
        let mut rows = vec![("no".into(), "off".into(), current == "no")];
        for i in 0..self.number("track-list/count").unwrap_or(0.) as usize {
            let base = format!("track-list/{i}");
            if self.string(&format!("{base}/type")).as_deref() != Some(kind) {
                continue;
            }
            let Some(id) = self.string(&format!("{base}/id")) else {
                continue;
            };
            let lang = self
                .string(&format!("{base}/lang"))
                .unwrap_or_else(|| "und".into());
            let title = self.string(&format!("{base}/title")).unwrap_or_default();
            let label = if title.is_empty() {
                format!("{lang} · {id}")
            } else {
                format!("{lang} · {title}")
            };
            let selected = current == id;
            rows.push((id, label, selected));
        }
        rows
    }

    fn number(&self, name: &str) -> Option<f64> {
        let mut x = 0f64;
        let name = CString::new(name).ok()?;
        (unsafe {
            (self.api.property)(
                self.handle,
                name.as_ptr(),
                5,
                &mut x as *mut _ as *mut c_void,
            )
        } >= 0)
            .then_some(x)
    }

    fn flag(&self, name: &str) -> Option<bool> {
        let mut x = 0i32;
        let name = CString::new(name).ok()?;
        (unsafe {
            (self.api.property)(
                self.handle,
                name.as_ptr(),
                3,
                &mut x as *mut _ as *mut c_void,
            )
        } >= 0)
            .then_some(x != 0)
    }

    fn poll_events(&mut self) {
        loop {
            let e = unsafe { (self.api.wait)(self.handle, 0.) };
            if e.is_null() {
                break;
            }
            let id = unsafe { (*e).id };
            match id {
                0 => break,
                6 => {
                    self.ended = false;
                }
                7 => {
                    let data = unsafe { (*e).data as *const EndFile };
                    let reason = if data.is_null() {
                        -1
                    } else {
                        unsafe { (*data).reason }
                    };
                    // reason 2 = stop (including replacement); 3 = quit; 5 = redirect.
                    if reason == 4 && (self.loaded || self.opening) {
                        self.error = Some(format!(
                            "Unable to play stream (mpv error {})",
                            if data.is_null() {
                                -1
                            } else {
                                unsafe { (*data).error }
                            }
                        ));
                        self.ended = true;
                        self.opening = false;
                    } else if reason == 0 && self.loaded {
                        self.ended = true;
                        self.opening = false;
                    }
                    self.loaded = false;
                }
                8 => {
                    self.loaded = true;
                    self.opening = false;
                    self.ended = false;
                    if let Some(s) = self.seek_on_load.take() {
                        if s > 0. {
                            self.seek(s);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    /// Poll events and upload a new software-rendered frame when needed.
    pub fn tick(&mut self, ctx: &egui::Context, width: usize, height: usize) -> bool {
        self.poll_events();
        if self.last_poll.elapsed().as_millis() >= 100 {
            self.last_poll = std::time::Instant::now();
            self.position = self.number("time-pos").unwrap_or(self.position);
            self.duration = self.number("duration").unwrap_or(self.duration);
            self.paused = self.flag("pause").unwrap_or(self.paused);
        }
        self.keep_display_awake(self.loaded && !self.paused && !self.ended && self.error.is_none());
        // Preserve the viewport aspect ratio when limiting software rendering resolution.
        let scale = (self.max_height * 16. / 9. / width.max(1) as f64)
            .min(self.max_height / height.max(1) as f64)
            .min(1.);
        let width = ((width as f64 * scale).round().max(64.) as usize + 3) & !3;
        let height = (height as f64 * scale).round().max(64.) as usize;
        let flags = unsafe { (self.api.update)(self.render) };
        if !self.loaded
            || (flags & 1 == 0 && self.texture.is_some() && self.size == [width, height])
        {
            return false;
        }
        self.size = [width, height];
        let stride = (width * 4 + 63) & !63;
        self.buffer.resize(stride * height + 64, 0);
        let offset = (64 - (self.buffer.as_ptr() as usize % 64)) % 64;
        let mut sz = [width as c_int, height as c_int];
        let mut stride_param = stride;
        let mut block = 0i32;
        let mut params = [
            Param {
                kind: 12,
                data: &mut block as *mut _ as *mut c_void,
            },
            Param {
                kind: 17,
                data: sz.as_mut_ptr() as *mut c_void,
            },
            Param {
                kind: 18,
                data: c"rgb0".as_ptr() as *mut c_void,
            },
            Param {
                kind: 19,
                data: &mut stride_param as *mut _ as *mut c_void,
            },
            Param {
                kind: 20,
                data: unsafe { self.buffer.as_mut_ptr().add(offset) } as *mut c_void,
            },
            Param {
                kind: 0,
                data: ptr::null_mut(),
            },
        ];
        let result = unsafe { (self.api.render)(self.render, params.as_mut_ptr()) };
        if result < 0 {
            self.error = Some(format!("Video render failed ({result})"));
            self.ended = true;
            return false;
        }
        let mut pixels = Vec::with_capacity(width * height);
        for row in self.buffer[offset..offset + stride * height].chunks_exact(stride) {
            for pixel in row[..width * 4].as_chunks::<4>().0 {
                pixels.push(egui::Color32::from_rgb(pixel[0], pixel[1], pixel[2]));
            }
        }
        let image = egui::ColorImage {
            size: [width, height],
            pixels,
        };
        if let Some(texture) = &mut self.texture {
            texture.set(image, egui::TextureOptions::LINEAR);
        } else {
            self.texture = Some(ctx.load_texture("mpv-video", image, egui::TextureOptions::LINEAR));
        }
        true
    }
}
impl Drop for Core {
    fn drop(&mut self) {
        self.keep_display_awake(false);
        unsafe {
            (self.api.free)(self.render);
            (self.api.destroy)(self.handle);
        }
    }
}

// The native handles are created, used and destroyed exclusively on this worker.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
type Tracks = Vec<(String, String, bool)>;
#[derive(Default, PartialEq)]
struct TrackState {
    tracks: [Tracks; 2],
    languages: [std::collections::HashMap<String, String>; 2],
}
#[derive(Default, PartialEq)]
struct Snapshot {
    generation: u64,
    texture: Option<egui::TextureHandle>,
    position: f64,
    duration: f64,
    paused: bool,
    loaded: bool,
    ended: bool,
    error: Option<String>,
    track_state: Arc<TrackState>,
}
enum Work {
    Load(u64, String, f64, bool),
    Stop(u64),
    Command(Vec<String>),
}
/// Native libmpv player controlled through a dedicated worker thread.
pub struct Player {
    tx: mpsc::Sender<Work>,
    shared: Arc<Mutex<Snapshot>>,
    dimensions: Arc<AtomicU64>,
    generation: u64,
    pub texture: Option<egui::TextureHandle>,
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub volume: f64,
    pub loaded: bool,
    pub ended: bool,
    pub error: Option<String>,
    track_state: Arc<TrackState>,
}
impl Player {
    /// Start the libmpv worker and create the UI-side state mirror.
    pub fn new(ctx: &egui::Context, volume: f64) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Mutex::new(Snapshot::default()));
        let dimensions = Arc::new(AtomicU64::new((1280u64 << 32) | 720));
        let (out, dims, ctx) = (shared.clone(), dimensions.clone(), ctx.clone());
        std::thread::Builder::new()
            .name("aster-mpv".into())
            .spawn(move || {
                let mut core = Core::new(volume);
                let mut generation = 0;
                let mut active = false;
                let mut track_state = Arc::new(TrackState::default());
                let mut track_poll = None::<std::time::Instant>;
                loop {
                    let first = if active {
                        rx.recv_timeout(std::time::Duration::from_millis(16))
                    } else {
                        rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
                    };
                    let mut work = match first {
                        Ok(w) => Some(w),
                        Err(mpsc::RecvTimeoutError::Timeout) => None,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    let mut failure = None;
                    while let Some(w) = work {
                        match w {
                            Work::Load(g, url, start, trailer) => {
                                generation = g;
                                active = true;
                                track_poll = None;
                                track_state = Arc::default();
                                failure = match &mut core {
                                    Ok(p) => p.load(&url, start, trailer).err(),
                                    Err(e) => Some(e.clone()),
                                };
                            }
                            Work::Stop(g) => {
                                generation = g;
                                active = false;
                                failure = None;
                                if let Ok(p) = &mut core {
                                    p.stop();
                                }
                            }
                            Work::Command(args) => {
                                if let Ok(p) = &core {
                                    let refs: Vec<_> = args.iter().map(String::as_str).collect();
                                    let _ = p.cmd(&refs);
                                }
                            }
                        }
                        work = rx.try_recv().ok();
                    }
                    let mut state = Snapshot {
                        generation,
                        track_state: track_state.clone(),
                        ..Default::default()
                    };
                    let mut frame_uploaded = false;
                    if let Ok(p) = &mut core {
                        if active && failure.is_none() {
                            let size = dims.load(Ordering::Relaxed);
                            frame_uploaded =
                                p.tick(&ctx, (size >> 32) as usize, (size & 0xffffffff) as usize);
                            if p.loaded
                                && track_poll.is_none_or(|last| last.elapsed().as_millis() >= 500)
                            {
                                track_poll = Some(std::time::Instant::now());
                                let mut updated = TrackState::default();
                                for sub in [false, true] {
                                    let i = sub as usize;
                                    updated.tracks[i] = p.tracks(sub);
                                    updated.languages[i] = updated.tracks[i]
                                        .iter()
                                        .filter_map(|(id, _, _)| {
                                            p.track_language(sub, id).map(|lang| (id.clone(), lang))
                                        })
                                        .collect();
                                }
                                if *track_state != updated {
                                    track_state = Arc::new(updated);
                                }
                            }
                        }
                        state.texture = p.texture.clone();
                        state.position = p.position;
                        state.duration = p.duration;
                        state.paused = p.paused;
                        state.loaded = active && p.loaded;
                        state.ended = active && p.ended;
                        state.error = if active { p.error.clone() } else { None };
                        state.track_state = track_state.clone();
                    }
                    if let Some(e) = failure {
                        state.error = Some(e);
                        state.ended = true;
                        active = false;
                    }
                    if state.ended {
                        active = false;
                    }
                    let changed = if let Ok(mut slot) = out.lock() {
                        if *slot == state {
                            false
                        } else {
                            *slot = state;
                            true
                        }
                    } else {
                        false
                    };
                    if frame_uploaded || changed {
                        ctx.request_repaint();
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            tx,
            shared,
            dimensions,
            generation: 0,
            texture: None,
            position: 0.,
            duration: 0.,
            paused: false,
            volume,
            loaded: false,
            ended: false,
            error: None,
            track_state: Arc::default(),
        })
    }
    /// Publish the target render dimensions and copy the latest worker snapshot.
    pub fn tick(&mut self, width: usize, height: usize) {
        self.dimensions
            .store(((width as u64) << 32) | height as u64, Ordering::Relaxed);
        if let Ok(s) = self.shared.lock() {
            if s.generation != self.generation {
                return;
            }
            self.texture = s.texture.clone();
            self.position = s.position;
            self.duration = s.duration;
            self.paused = s.paused;
            self.loaded = s.loaded;
            self.ended = s.ended;
            self.error = s.error.clone();
            self.track_state.clone_from(&s.track_state);
        }
    }
    /// Queue a command for the worker thread.
    pub fn cmd(&self, args: &[&str]) -> Result<(), String> {
        self.tx
            .send(Work::Command(args.iter().map(|s| s.to_string()).collect()))
            .map_err(|e| e.to_string())
    }
    /// Queue a stream load and invalidate snapshots from the previous stream.
    pub fn load(&mut self, url: &str, start: f64, trailer: bool) -> Result<(), String> {
        self.generation = self.generation.wrapping_add(1);
        self.texture = None;
        self.loaded = false;
        self.ended = false;
        self.error = None;
        self.position = 0.;
        self.duration = 0.;
        self.paused = false;
        self.track_state = Arc::default();
        self.tx
            .send(Work::Load(self.generation, url.into(), start, trailer))
            .map_err(|e| e.to_string())
    }
    /// Stop the active stream and invalidate its outstanding worker snapshot.
    pub fn stop(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.texture = None;
        self.loaded = false;
        self.ended = false;
        let _ = self.tx.send(Work::Stop(self.generation));
    }
    /// Seek to an absolute playback position in seconds.
    pub fn seek(&mut self, sec: f64) {
        let _ = self.cmd(&["seek", &sec.max(0.).to_string(), "absolute+exact"]);
    }
    /// Seek relative to the current playback position.
    pub fn relative(&mut self, sec: f64) {
        let _ = self.cmd(&["seek", &sec.to_string(), "relative"]);
    }
    /// Toggle pause state on the worker thread.
    pub fn toggle(&mut self) {
        let _ = self.cmd(&["cycle", "pause"]);
    }
    /// Clamp volume to the libmpv range and update local state on success.
    pub fn set_volume(&mut self, v: f64) {
        let v = v.clamp(0., 100.);
        if self.cmd(&["set", "volume", &v.to_string()]).is_ok() {
            self.volume = v;
        }
    }
    /// Return the latest audio or subtitle tracks from the worker snapshot.
    pub fn tracks(&self, sub: bool) -> Tracks {
        self.track_state.tracks[sub as usize].clone()
    }
    /// Look up the cached language code for an audio or subtitle track.
    pub fn track_language(&self, sub: bool, id: &str) -> Option<String> {
        if id == "no" {
            Some("no".into())
        } else {
            self.track_state.languages[sub as usize].get(id).cloned()
        }
    }
    /// Select a track matching a saved language preference, if one is present.
    pub fn restore_language(&self, sub: bool, language: &str) -> bool {
        let property = if sub { "sid" } else { "aid" };
        if language == "no" {
            return self.cmd(&["set", property, "no"]).is_ok();
        }
        self.track_state.tracks[sub as usize]
            .iter()
            .find(|(id, _, _)| {
                self.track_language(sub, id)
                    .is_some_and(|s| s.eq_ignore_ascii_case(language))
            })
            .is_some_and(|(id, _, _)| self.cmd(&["set", property, id]).is_ok())
    }
}

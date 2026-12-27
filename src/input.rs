use eframe::egui::{self, Vec2};
/// egui-winit handles native wheel phases/pixel deltas and native pinch events
/// exposed by winit. The fallback is a short inactivity timeout where no phase
/// is forwarded (notably mouse wheels and several Linux compositors).
pub struct Gestures {
    pub pan: Vec2,
    pub zoom: f32,
    pub active: bool,
    pub released: bool,
    pub finger_released: bool,
    pub pan_release_velocity: Vec2,
    pub sheet_velocity: Option<f32>,
    pub pinch_velocity: Option<f32>,
    pub back: bool,
    pub swipe_released: bool,
    pub swipe_active: bool,
    pub swipe_cancelled: bool,
    pub pinch_cancelled: bool,
    pub swipe_delta: f32,
    pub swipe_velocity: f32,
    pub menu: bool,
    pub sheet_delta: f32,
    pub sheet_active: bool,
    pub sheet_released: bool,
}
pub struct Adapter {
    idle: f32,
    moving: bool,
    wheel_idle: f32,
    wheel_active: bool,
    wheel_axis: Option<bool>,
    swipe_latched: bool,
    swipe_velocity: f32,
    #[cfg(not(target_arch = "wasm32"))]
    phone_phase: Option<PhonePhase>,
    #[cfg(not(target_arch = "wasm32"))]
    phone_release: Option<Vec2>,
}
impl Default for Adapter {
    fn default() -> Self {
        Self {
            idle: 1.,
            moving: false,
            wheel_idle: 1.,
            wheel_active: false,
            wheel_axis: None,
            swipe_latched: false,
            swipe_velocity: 0.,
            #[cfg(not(target_arch = "wasm32"))]
            phone_phase: None,
            #[cfg(not(target_arch = "wasm32"))]
            phone_release: None,
        }
    }
}
impl Adapter {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn phone_motion(&mut self, pinch: bool, velocity: Option<Vec2>) {
        self.phone_phase = Some(PhonePhase {
            pinch,
            remaining: 1.5,
            cancelled: false,
            velocity,
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn phone_finish(&mut self, pinch: bool, cancelled: bool, velocity: Option<Vec2>) {
        if let Some(phase) = self
            .phone_phase
            .as_mut()
            .filter(|phase| phase.pinch == pinch)
        {
            phase.remaining = 0.;
            phase.cancelled = cancelled;
            phase.velocity = if cancelled {
                Some(Vec2::ZERO)
            } else {
                velocity
            };
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn phone_release(&mut self, velocity: Vec2) {
        self.phone_release = Some(velocity);
    }

    pub fn needs_tick(&self) -> bool {
        let native =
            self.moving || self.wheel_active || self.wheel_axis.is_some() || self.swipe_latched;
        #[cfg(not(target_arch = "wasm32"))]
        return native || self.phone_phase.is_some();
        #[cfg(target_arch = "wasm32")]
        native
    }

    pub fn read(&mut self, ctx: &egui::Context, dt: f32) -> Gestures {
        let (zoom, menu, back, motion, wheel) = ctx.input(|i| {
            let zoom = i.zoom_delta();
            (
                zoom,
                i.pointer.button_pressed(egui::PointerButton::Secondary)
                    || i.key_pressed(egui::Key::Tab),
                i.key_pressed(egui::Key::Escape),
                {
                    let mut raw = None;
                    for event in &i.events {
                        if let egui::Event::MouseMoved(delta) = event {
                            *raw.get_or_insert(Vec2::ZERO) += *delta;
                        }
                    }
                    raw.unwrap_or_else(|| i.pointer.delta())
                },
                i.raw_scroll_delta,
            )
        });
        let (scroll_phase, pinch_phase) = native_phases();
        #[cfg(not(target_arch = "wasm32"))]
        let phone_velocity = self.phone_phase.as_mut().and_then(|phone| {
            phone
                .velocity
                .take()
                .map(|velocity| (phone.pinch, velocity))
        });
        #[cfg(target_arch = "wasm32")]
        let phone_velocity: Option<(bool, Vec2)> = None;
        #[cfg(not(target_arch = "wasm32"))]
        let (scroll_phase, pinch_phase) = if let Some(phone) = &mut self.phone_phase {
            if phone.remaining > 0. {
                phone.remaining -= dt;
                phone.cancelled = phone.remaining <= 0.;
            }
            let phase = Phase {
                active: phone.remaining > 0.,
                ended: phone.remaining <= 0.,
                cancelled: phone.cancelled,
                known: true,
                momentum: false,
            };
            let pinch = phone.pinch;
            if phase.ended {
                self.phone_phase = None;
            }
            if pinch {
                (scroll_phase, phase)
            } else {
                (phase, pinch_phase)
            }
        } else {
            (scroll_phase, pinch_phase)
        };
        #[cfg(target_os = "macos")]
        let finger_released = native::finger_release();
        #[cfg(not(target_os = "macos"))]
        let finger_released = false;
        #[cfg(not(target_arch = "wasm32"))]
        let phone_release = self.phone_release.take();
        #[cfg(target_arch = "wasm32")]
        let phone_release: Option<Vec2> = None;
        let finger_released = phone_release.is_some() || finger_released;
        let scroll_velocity = phone_velocity
            .filter(|(pinch, _)| !pinch)
            .map(|(_, velocity)| velocity);
        let pinch_velocity = phone_velocity
            .filter(|(pinch, _)| *pinch)
            .map(|(_, velocity)| velocity.x);
        let wheel = if scroll_phase.momentum {
            Vec2::ZERO
        } else {
            wheel
        };
        let zoom = if zoom.is_finite() && zoom > 0.0 {
            zoom.clamp(0.3, 3.0)
        } else {
            1.
        };
        let mut pan = motion;
        if !pan.x.is_finite() || !pan.y.is_finite() {
            pan = Vec2::ZERO;
        }
        if (zoom - 1.).abs() > 0.001 {
            pan = Vec2::ZERO;
        }
        let was_wheel = self.wheel_active;
        let mut sheet_delta = 0.;
        let mut swipe_released = false;
        let mut swipe_delta = 0.;
        if wheel.length_sq() > 0.01 {
            self.wheel_idle = 0.;
            if (zoom - 1.).abs() > 0.001 {
                self.swipe_latched = true;
            } else if !self.swipe_latched {
                let horizontal = *self.wheel_axis.get_or_insert(wheel.x.abs() > wheel.y.abs());
                if horizontal {
                    swipe_delta = wheel.x / 180.;
                    if scroll_velocity.is_none() {
                        let weight = 1. - (-dt.max(0.001) / 0.035).exp();
                        self.swipe_velocity +=
                            (swipe_delta / dt.max(0.008) - self.swipe_velocity) * weight;
                    }
                } else {
                    self.wheel_active = true;
                    sheet_delta = wheel.y;
                }
            }
            pan = Vec2::ZERO;
        } else {
            self.wheel_idle += dt;
            if !scroll_phase.known && self.wheel_idle > 0.085 {
                self.wheel_active = false;
            }
            if !scroll_phase.known
                && self.wheel_idle > 0.115
                && self.wheel_axis == Some(true)
                && !self.swipe_latched
            {
                swipe_released = true;
                self.swipe_latched = true;
            }
            if !scroll_phase.known && self.wheel_idle > 0.22 {
                self.wheel_axis = None;
                self.swipe_velocity = 0.;
                self.swipe_latched = false;
            }
        }
        if let Some(velocity) = scroll_velocity {
            self.swipe_velocity = velocity.x / 180.;
        } else if scroll_phase.active && wheel.length_sq() <= 0.01 {
            self.swipe_velocity *= (-dt / 0.05).exp();
        }
        if scroll_phase.ended {
            swipe_released = self.wheel_axis == Some(true);
            self.wheel_active = false;
            self.wheel_axis = None;
            self.swipe_latched = false;
        }
        let was = self.moving;
        if pan.length_sq() > 0.01 || (zoom - 1.).abs() > 0.001 {
            self.idle = 0.;
            self.moving = true;
        } else {
            self.idle += dt;
            if !pinch_phase.active && self.idle > 0.115 {
                self.moving = false;
            }
        }
        if pinch_phase.ended {
            self.moving = false;
        }
        let gestures = Gestures {
            pan,
            zoom,
            active: self.moving,
            released: (was || pinch_phase.ended) && !self.moving,
            finger_released,
            pan_release_velocity: phone_release.unwrap_or(Vec2::ZERO),
            sheet_velocity: scroll_velocity.map(|velocity| velocity.y),
            pinch_velocity,
            back,
            swipe_released,
            swipe_active: self.wheel_axis == Some(true)
                && !self.swipe_latched
                && (scroll_phase.active || (!scroll_phase.known && self.wheel_idle <= 0.115)),
            swipe_cancelled: scroll_phase.cancelled,
            pinch_cancelled: pinch_phase.cancelled,
            swipe_delta,
            swipe_velocity: self.swipe_velocity,
            menu,
            sheet_delta,
            sheet_active: self.wheel_active,
            sheet_released: was_wheel && !self.wheel_active,
        };
        if scroll_phase.ended {
            self.swipe_velocity = 0.;
        }
        gestures
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct PhonePhase {
    pinch: bool,
    remaining: f32,
    cancelled: bool,
    velocity: Option<Vec2>,
}

// AppKit supplies physical gesture phases, unlike egui's aggregated scroll delta.
// Observe events before winit translates them; always forward the original event.
#[derive(Clone, Copy, Default)]
struct Phase {
    active: bool,
    ended: bool,
    cancelled: bool,
    known: bool,
    momentum: bool,
}
#[cfg(target_os = "macos")]
mod native {
    use super::Phase;
    use std::{
        ffi::{c_char, c_void},
        sync::{Mutex, OnceLock},
    };
    type Obj = *mut c_void;
    type SendEvent = unsafe extern "C" fn(Obj, Obj, Obj);
    static TOUCH_END: OnceLock<SendEvent> = OnceLock::new();
    static FINGER_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    unsafe extern "C" fn touch_end(view: Obj, cmd: Obj, event: Obj) {
        let send: unsafe extern "C" fn(Obj, Obj, usize, Obj) -> Obj =
            std::mem::transmute(objc_msgSend as *const ());
        // NSTouchPhaseTouching = began | moved | stationary.
        let remaining = send(event, selector(b"touchesMatchingPhase:inView:\0"), 7, view);
        if !remaining.is_null() && number(remaining, b"count\0") == 0 {
            FINGER_UP.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(original) = TOUCH_END.get() {
            original(view, cmd, event);
        }
    }
    pub fn finger_release() -> bool {
        unsafe {
            let send: unsafe extern "C" fn(Obj, Obj) -> Obj =
                std::mem::transmute(objc_msgSend as *const ());
            let app = send(
                objc_getClass(c"NSApplication".as_ptr()),
                selector(b"sharedApplication\0"),
            );
            let window = send(app, selector(b"keyWindow\0"));
            let view = send(window, selector(b"contentView\0"));
            if !view.is_null() {
                let cls = object_getClass(view);
                let sel = selector(b"touchesEndedWithEvent:\0");
                let method = class_getInstanceMethod(cls, sel);
                if !method.is_null() && TOUCH_END.set(method_getImplementation(method)).is_ok() {
                    class_replaceMethod(cls, sel, touch_end, method_getTypeEncoding(method));
                }
                let set: unsafe extern "C" fn(Obj, Obj, usize) =
                    std::mem::transmute(objc_msgSend as *const ());
                set(view, selector(b"setAllowedTouchTypes:\0"), 2);
                set(view, selector(b"setWantsRestingTouches:\0"), 1);
            }
        }
        FINGER_UP.swap(false, std::sync::atomic::Ordering::Relaxed)
    }
    static ORIGINAL: OnceLock<SendEvent> = OnceLock::new();
    static PHASES: Mutex<(Phase, Phase)> = Mutex::new((
        Phase {
            active: false,
            ended: false,
            cancelled: false,
            known: false,
            momentum: false,
        },
        Phase {
            active: false,
            ended: false,
            cancelled: false,
            known: false,
            momentum: false,
        },
    ));
    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> Obj;
        fn sel_registerName(name: *const c_char) -> Obj;
        fn object_getClass(obj: Obj) -> Obj;
        fn class_getInstanceMethod(cls: Obj, sel: Obj) -> Obj;
        fn method_getImplementation(method: Obj) -> SendEvent;
        fn method_getTypeEncoding(method: Obj) -> *const c_char;
        fn class_replaceMethod(cls: Obj, sel: Obj, imp: SendEvent, types: *const c_char) -> Obj;
        fn objc_msgSend();
    }
    unsafe fn selector(name: &[u8]) -> Obj {
        sel_registerName(name.as_ptr().cast())
    }
    unsafe fn number(obj: Obj, name: &[u8]) -> usize {
        let send: unsafe extern "C" fn(Obj, Obj) -> usize =
            std::mem::transmute(objc_msgSend as *const ());
        send(obj, selector(name))
    }
    unsafe extern "C" fn observe(app: Obj, cmd: Obj, event: Obj) {
        let kind = number(event, b"type\0");
        if kind == 22 || kind == 30 {
            let phase = number(event, b"phase\0");
            let momentum = if kind == 22 {
                number(event, b"momentumPhase\0")
            } else {
                0
            };
            if let Ok(mut pair) = PHASES.lock() {
                let state = if kind == 22 { &mut pair.0 } else { &mut pair.1 };
                state.momentum = momentum != 0;
                if momentum == 0 {
                    if phase & (1 | 2 | 4 | 32) != 0 {
                        state.known = true;
                        state.active = true;
                    }
                    if phase & (8 | 16) != 0 {
                        state.known = true;
                        state.active = false;
                        state.ended = true;
                        state.cancelled = phase & 16 != 0;
                    }
                    if phase == 0 && !state.active && !state.ended {
                        state.known = false;
                    }
                }
            }
        }
        if let Some(original) = ORIGINAL.get() {
            original(app, cmd, event);
        }
    }
    pub fn install() {
        unsafe {
            let cls = objc_getClass(c"NSApplication".as_ptr().cast());
            if cls.is_null() {
                return;
            }
            let send: unsafe extern "C" fn(Obj, Obj) -> Obj =
                std::mem::transmute(objc_msgSend as *const ());
            let app = send(cls, selector(b"sharedApplication\0"));
            if app.is_null() {
                return;
            }
            let cls = object_getClass(app);
            let sel = selector(b"sendEvent:\0");
            let method = class_getInstanceMethod(cls, sel);
            if method.is_null() {
                return;
            }
            if ORIGINAL.set(method_getImplementation(method)).is_ok() {
                class_replaceMethod(cls, sel, observe, method_getTypeEncoding(method));
            }
        }
    }
    pub fn read() -> (Phase, Phase) {
        let mut pair = PHASES.lock().unwrap_or_else(|e| e.into_inner());
        let result = *pair;
        pair.0.ended = false;
        pair.0.cancelled = false;
        pair.1.ended = false;
        pair.1.cancelled = false;
        result
    }
}
#[cfg(not(target_arch = "wasm32"))]
pub fn install_native_phases() {
    #[cfg(target_os = "macos")]
    native::install();
}
fn native_phases() -> (Phase, Phase) {
    #[cfg(target_os = "macos")]
    {
        native::read()
    }
    #[cfg(not(target_os = "macos"))]
    {
        (Phase::default(), Phase::default())
    }
}

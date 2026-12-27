use eframe::egui::{self, Vec2};

pub(crate) const TWO_FINGER_TAP_KEY: egui::Key = egui::Key::F13;

/// egui-winit handles native wheel phases/pixel deltas and native pinch events
/// exposed by winit. The fallback is a short inactivity timeout where no phase
/// is forwarded (notably mouse wheels and several Linux compositors).
#[derive(Default)]
pub struct Gestures {
    /// Discrete keyboard, remote, and pointer actions for this frame.
    pub navigation: Navigation,
    /// Accumulated pointer or touch movement in egui points.
    pub pan: Vec2,
    /// Accumulated pinch scale change.
    pub zoom: f32,
    /// Whether a continuous gesture is currently active.
    pub active: bool,
    /// Whether the current gesture ended in this frame.
    pub released: bool,
    /// Whether a touch contact ended in this frame.
    pub finger_released: bool,
    /// Pointer velocity sampled at release, in points per second.
    pub pan_release_velocity: Vec2,
    /// Release velocity for a vertically dragged sheet.
    pub sheet_velocity: Option<f32>,
    /// Release velocity for a pinch gesture.
    pub pinch_velocity: Option<f32>,
    /// Whether a back action was requested.
    pub back: bool,
    /// Whether a horizontal transition swipe ended this frame.
    pub swipe_released: bool,
    /// Whether a horizontal transition swipe is active.
    pub swipe_active: bool,
    /// Whether the horizontal swipe was cancelled.
    pub swipe_cancelled: bool,
    /// Whether the pinch gesture was cancelled.
    pub pinch_cancelled: bool,
    /// Normalized horizontal transition movement.
    pub swipe_delta: f32,
    /// Normalized horizontal transition velocity.
    pub swipe_velocity: f32,
    /// Whether the menu gesture was recognized.
    pub menu: bool,
    /// Vertical movement applied to a sheet.
    pub sheet_delta: f32,
    /// Whether a sheet drag is active.
    pub sheet_active: bool,
    /// Whether a sheet drag ended this frame.
    pub sheet_released: bool,
}

/// Input actions from physical or remote keyboards and pointer buttons.
/// Directional keys produce completed normalized gesture samples.
#[derive(Clone, Copy, Default)]
pub struct Navigation {
    /// Directional input expressed in normalized selection steps.
    pub direction: Vec2,
    /// Whether the primary action is held.
    pub activate: bool,
    /// Whether Enter or its equivalent is held.
    pub enter: bool,
    /// Whether Enter was pressed this frame.
    pub enter_once: bool,
    /// Whether Back/Escape was pressed this frame.
    pub back_once: bool,
    /// Whether Space is held.
    pub space: bool,
    /// Whether the primary pointer button was pressed this frame.
    pub pointer_pressed: bool,
    /// Whether the primary pointer button is held.
    pub pointer_held: bool,
    /// Whether the primary pointer button was released this frame.
    pub pointer_released: bool,
    /// Whether any pointer button was pressed this frame.
    pub any_pointer_pressed: bool,
    /// Whether the app currently has keyboard focus.
    pub focused: bool,
    /// Current input time in seconds.
    pub time: f64,
    /// Number key pressed this frame, if any.
    pub number: Option<u8>,
}

impl Navigation {
    pub fn directional(self, direction: Direction) -> TransitionGesture {
        let delta = self.direction.dot(direction.vector()).max(0.);
        TransitionGesture {
            delta,
            velocity: None,
            active: delta > 0.,
            released: delta > 0.,
            cancelled: false,
        }
    }

    pub fn vertical_step(self) -> i32 {
        self.direction.y as i32
    }

    /// Accumulate continuous movement until it selects a direction. A discrete
    /// directional action takes priority and consumes any partial movement.
    pub fn step(self, accumulated: &mut f32, delta: f32, threshold: f32) -> i32 {
        *accumulated += delta;
        let down = self.directional(Direction::Down);
        let up = self.directional(Direction::Up);
        let keys = down.progress(0.) as i32 - up.progress(0.) as i32;
        if down.released || up.released {
            *accumulated = 0.;
            keys
        } else {
            Self::motion_step(accumulated, threshold)
        }
    }

    pub fn motion_step(accumulated: &mut f32, threshold: f32) -> i32 {
        if accumulated.abs() >= threshold {
            let step = accumulated.signum() as i32;
            *accumulated = 0.;
            step
        } else {
            0
        }
    }
}

/// A normalized cardinal direction used by selection and transition logic.
#[derive(Clone, Copy)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

impl Direction {
    fn vector(self) -> Vec2 {
        match self {
            Self::Up => Vec2::new(0., -1.),
            Self::Down => Vec2::new(0., 1.),
            Self::Left => Vec2::new(-1., 0.),
            Self::Right => Vec2::new(1., 0.),
        }
    }
}

/// A directional view of a horizontal two-finger gesture. Progress belongs
/// to the consumer because a gesture can start partway through a transition.
#[derive(Clone, Copy)]
pub enum SwipeDirection {
    Left,
    Right,
}

/// A vertical direction used when normalizing sheet drags.
#[derive(Clone, Copy)]
pub enum VerticalDirection {
    Up,
    Down,
}

/// A normalized gesture sample. `delta` and `velocity` use the same units as
/// progress: one unit traverses the whole transition.
#[derive(Clone, Copy, Debug)]
pub struct TransitionGesture {
    /// Signed movement in units where one traverses the full transition.
    pub delta: f32,
    /// Optional release velocity in transition units per second.
    pub velocity: Option<f32>,
    /// Whether the gesture is currently active.
    pub active: bool,
    /// Whether the gesture ended in this sample.
    pub released: bool,
    /// Whether the gesture was cancelled.
    pub cancelled: bool,
}

impl TransitionGesture {
    /// Apply this sample's movement to an existing transition position.
    pub fn progress(self, t: f32) -> f32 {
        (t + self.delta).clamp(0., 1.)
    }

    /// Use the supplied velocity or smooth a velocity estimate from movement.
    pub fn velocity(self, previous: f32, dt: f32) -> f32 {
        let weight = 1. - (-dt.max(0.001) / 0.035).exp();
        self.velocity
            .unwrap_or(previous + (self.delta / dt.max(0.008) - previous) * weight)
            .clamp(-5., 5.)
    }

    /// Decide whether a completed gesture should finish the transition.
    pub fn committed(self, t: f32, velocity: f32) -> bool {
        self.released && !self.cancelled && crate::motion::back_should_commit(t, velocity)
    }
}

impl Gestures {
    pub fn swipe_started(&self, direction: SwipeDirection) -> bool {
        self.swipe_active && self.swipe_delta * direction.sign() > 0.
    }

    pub fn local_back(&self) -> bool {
        self.back
            || self.menu
            || self.swipe_started(SwipeDirection::Right)
            || (self.active && self.zoom < 0.999)
    }

    pub fn horizontal(&self, direction: SwipeDirection) -> TransitionGesture {
        TransitionGesture {
            delta: self.swipe_delta * direction.sign(),
            velocity: Some(self.swipe_velocity * direction.sign()),
            active: self.swipe_active,
            released: self.swipe_released,
            cancelled: self.swipe_cancelled,
        }
    }

    pub fn vertical(&self, distance: f32, direction: VerticalDirection) -> TransitionGesture {
        let distance = distance.max(1.);
        let sign = match direction {
            VerticalDirection::Up => -1.,
            VerticalDirection::Down => 1.,
        };
        TransitionGesture {
            delta: sign * self.sheet_delta / distance,
            velocity: self.sheet_velocity.map(|v| sign * v / distance),
            active: self.sheet_active,
            released: self.sheet_released,
            cancelled: self.swipe_cancelled,
        }
    }

    pub fn pinch_back(&self) -> TransitionGesture {
        TransitionGesture {
            delta: -self.zoom.ln() / 0.24,
            velocity: self.pinch_velocity.map(|v| -v / 0.24),
            active: self.active,
            released: self.released,
            cancelled: self.pinch_cancelled,
        }
    }

    pub fn swipe_progress(&self, progress: f32, direction: SwipeDirection) -> f32 {
        self.horizontal(direction).progress(progress)
    }

    pub fn swipe_velocity(&self, direction: SwipeDirection) -> f32 {
        self.horizontal(direction).velocity.unwrap().clamp(-5., 5.)
    }

    pub fn swipe_finished(&self, focused: bool) -> bool {
        self.swipe_released || !self.swipe_active || self.back || !focused
    }

    pub fn swipe_committed(&self, progress: f32, direction: SwipeDirection, focused: bool) -> bool {
        !self.back
            && focused
            && self
                .horizontal(direction)
                .committed(progress, self.swipe_velocity(direction))
    }
}

impl SwipeDirection {
    fn sign(self) -> f32 {
        match self {
            Self::Left => -1.,
            Self::Right => 1.,
        }
    }
}

/// Converts egui and native gesture events into normalized app input samples.
pub struct Adapter {
    idle: f32,
    moving: bool,
    wheel_idle: f32,
    wheel_active: bool,
    wheel_axis: Option<bool>,
    swipe_latched: bool,
    swipe_velocity: f32,
    list_hold_direction: f32,
    list_hold_idle: f32,
    list_hold_elapsed: f32,
    #[cfg(not(target_arch = "wasm32"))]
    phone_pan_active: bool,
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
            list_hold_direction: 0.,
            list_hold_idle: 0.,
            list_hold_elapsed: 0.,
            #[cfg(not(target_arch = "wasm32"))]
            phone_pan_active: false,
            #[cfg(not(target_arch = "wasm32"))]
            phone_phase: None,
            #[cfg(not(target_arch = "wasm32"))]
            phone_release: None,
        }
    }
}
impl Adapter {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn phone_pan(&mut self) {
        self.phone_pan_active = true;
    }
    #[cfg(not(target_arch = "wasm32"))]
    /// Supply the current phase and optional release velocity from the phone pad.
    pub fn phone_motion(&mut self, pinch: bool, velocity: Option<Vec2>) {
        self.phone_phase = Some(PhonePhase {
            pinch,
            remaining: 1.5,
            cancelled: false,
            velocity,
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// End the matching phone gesture and preserve its cancellation state.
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
    /// Supply the pointer velocity recorded when the phone pad was released.
    pub fn phone_release(&mut self, velocity: Vec2) {
        self.phone_pan_active = false;
        self.phone_release = Some(velocity);
    }

    /// Continue a vertical list gesture while the same finger remains down.
    pub fn list_hold(&mut self, pan: Vec2, enabled: bool, dt: f32) -> f32 {
        #[cfg(target_os = "macos")]
        let native_down = native::finger_down();
        #[cfg(not(target_os = "macos"))]
        let native_down = false;
        #[cfg(not(target_arch = "wasm32"))]
        let held = native_down || self.phone_pan_active;
        #[cfg(target_arch = "wasm32")]
        let held = native_down;
        if !enabled || !held {
            self.list_hold_direction = 0.;
            self.list_hold_idle = 0.;
            self.list_hold_elapsed = 0.;
            return 0.;
        }
        if pan.length_sq() > 0.01 {
            if pan.y.abs() > pan.x.abs() {
                if self.list_hold_direction != pan.y.signum() {
                    self.list_hold_elapsed = 0.;
                }
                self.list_hold_direction = pan.y.signum();
            } else {
                self.list_hold_direction = 0.;
                self.list_hold_elapsed = 0.;
            }
            self.list_hold_idle = 0.;
            return 0.;
        }
        self.list_hold_idle += dt;
        if self.list_hold_direction == 0. || self.list_hold_idle < 0.3 {
            return 0.;
        }
        self.list_hold_elapsed += dt;
        self.list_hold_direction * (90. + 450. * self.list_hold_elapsed.min(2.)) * dt
    }

    /// Whether animation or gesture fallback state still needs frame updates.
    pub fn needs_tick(&self) -> bool {
        let native =
            self.moving || self.wheel_active || self.wheel_axis.is_some() || self.swipe_latched;
        #[cfg(not(target_arch = "wasm32"))]
        return native || self.phone_phase.is_some() || self.list_hold_direction != 0.;
        #[cfg(target_arch = "wasm32")]
        native
    }

    /// Read and normalize all input events for one application frame.
    pub fn read(&mut self, ctx: &egui::Context, dt: f32) -> Gestures {
        let (navigation, back, tab) = ctx.input(|i| {
            let once = |key| {
                i.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key {
                            key: pressed_key,
                            pressed: true,
                            repeat: false,
                            ..
                        } if *pressed_key == key
                    )
                })
            };
            let pointer_pressed = i.pointer.button_pressed(egui::PointerButton::Primary);
            let enter = i.key_pressed(egui::Key::Enter);
            let navigation = Navigation {
                direction: Vec2::new(
                    i32::from(i.key_pressed(egui::Key::ArrowRight)) as f32
                        - i32::from(i.key_pressed(egui::Key::ArrowLeft)) as f32,
                    i32::from(i.key_pressed(egui::Key::ArrowDown)) as f32
                        - i32::from(i.key_pressed(egui::Key::ArrowUp)) as f32,
                ),
                activate: enter || pointer_pressed,
                enter,
                enter_once: once(egui::Key::Enter),
                back_once: once(egui::Key::Escape) || once(egui::Key::Backspace),
                space: i.key_pressed(egui::Key::Space),
                pointer_pressed,
                pointer_held: i.pointer.button_down(egui::PointerButton::Primary),
                pointer_released: i.pointer.button_released(egui::PointerButton::Primary),
                any_pointer_pressed: i.pointer.any_pressed(),
                focused: i.focused,
                time: i.time,
                number: if i.key_pressed(egui::Key::Num3) {
                    Some(3)
                } else if i.key_pressed(egui::Key::Num1) {
                    Some(1)
                } else if i.key_pressed(egui::Key::Num2) {
                    Some(2)
                } else {
                    None
                },
            };
            (navigation, once(egui::Key::Escape), once(egui::Key::Tab))
        });
        let (zoom, menu, motion, wheel) = ctx.input(|i| {
            let zoom = i.zoom_delta();
            (
                zoom,
                tab,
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

        // Native phase events distinguish a completed swipe from an idle timeout.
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
        // Momentum belongs to touchpad scrolling and should not become UI motion.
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
            navigation,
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

#[cfg(all(test, not(target_arch = "wasm32")))]
mod list_hold_tests {
    use super::*;

    #[test]
    fn held_list_motion_accelerates_and_stops_on_release() {
        let mut adapter = Adapter::default();
        adapter.phone_pan();
        assert_eq!(adapter.list_hold(Vec2::new(0., 40.), true, 0.016), 0.);
        assert_eq!(adapter.list_hold(Vec2::ZERO, true, 0.2), 0.);
        let early = adapter.list_hold(Vec2::ZERO, true, 0.1);
        let later = adapter.list_hold(Vec2::ZERO, true, 0.1);
        assert!(later > early && early > 0.);
        adapter.phone_release(Vec2::ZERO);
        assert_eq!(adapter.list_hold(Vec2::ZERO, true, 0.1), 0.);
    }
}

#[cfg(not(target_arch = "wasm32"))]
/// Synthetic phase state used for gestures received from the phone controller.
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
    static TOUCH_BEGIN: OnceLock<SendEvent> = OnceLock::new();
    static FINGER_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    static FINGER_DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    unsafe extern "C" fn touch_begin(view: Obj, cmd: Obj, event: Obj) {
        FINGER_DOWN.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(original) = TOUCH_BEGIN.get() {
            original(view, cmd, event);
        }
    }
    pub fn finger_down() -> bool {
        FINGER_DOWN.load(std::sync::atomic::Ordering::Relaxed)
    }
    unsafe extern "C" fn touch_end(view: Obj, cmd: Obj, event: Obj) {
        let send: unsafe extern "C" fn(Obj, Obj, usize, Obj) -> Obj =
            std::mem::transmute(objc_msgSend as *const ());
        // NSTouchPhaseTouching = began | moved | stationary.
        let remaining = send(event, selector(b"touchesMatchingPhase:inView:\0"), 7, view);
        if !remaining.is_null() && number(remaining, b"count\0") == 0 {
            FINGER_UP.store(true, std::sync::atomic::Ordering::Relaxed);
            FINGER_DOWN.store(false, std::sync::atomic::Ordering::Relaxed);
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
                let begin_sel = selector(b"touchesBeganWithEvent:\0");
                let begin_method = class_getInstanceMethod(cls, begin_sel);
                if !begin_method.is_null()
                    && TOUCH_BEGIN
                        .set(method_getImplementation(begin_method))
                        .is_ok()
                {
                    class_replaceMethod(
                        cls,
                        begin_sel,
                        touch_begin,
                        method_getTypeEncoding(begin_method),
                    );
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transition_samples_normalize_direction_distance_and_release() {
        let g = Gestures {
            zoom: 1.,
            swipe_delta: -0.3,
            swipe_velocity: -1.,
            swipe_released: true,
            sheet_delta: 100.,
            sheet_velocity: Some(200.),
            sheet_released: true,
            ..Default::default()
        };
        let left = g.horizontal(SwipeDirection::Left);
        assert!((left.progress(0.3) - 0.6).abs() < 0.0001);
        assert!(left.committed(0.4, left.velocity(0., 0.016)));
        assert_eq!(g.horizontal(SwipeDirection::Right).progress(0.1), 0.);
        let vertical = g.vertical(200., VerticalDirection::Down);
        assert_eq!(vertical.progress(0.25), 0.75);
        assert_eq!(vertical.velocity(0., 0.016), 1.);
        assert_eq!(g.vertical(200., VerticalDirection::Up).progress(0.75), 0.25);
        assert!(!TransitionGesture {
            cancelled: true,
            ..left
        }
        .committed(1., 1.));
    }

    #[test]
    fn pinch_progress_and_velocity_use_the_same_scale() {
        let g = Gestures {
            zoom: (-0.12_f32).exp(),
            pinch_velocity: Some(-0.24),
            ..Default::default()
        };
        let pinch = g.pinch_back();
        assert!((pinch.progress(0.) - 0.5).abs() < 0.0001);
        assert_eq!(pinch.velocity(0., 0.016), 1.);
    }

    #[test]
    fn directional_actions_and_motion_share_selection() {
        let mut accumulated = 0.;
        let motion = Navigation::default();
        assert_eq!(motion.step(&mut accumulated, 15., 30.), 0);
        assert_eq!(motion.step(&mut accumulated, 15., 30.), 1);
        assert_eq!(accumulated, 0.);
        let up = Navigation {
            direction: Vec2::new(0., -1.),
            ..Default::default()
        };
        let sample = up.directional(Direction::Up);
        assert!(sample.released);
        assert_eq!(sample.progress(0.), 1.);
        assert!(sample.committed(sample.progress(0.), 0.));
        assert_eq!(up.step(&mut accumulated, 10., 30.), -1);
        assert_eq!(accumulated, 0.);
    }
}

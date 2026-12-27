//! Browser pointer-lock handling for relative mouse movement.

use eframe::egui::{self, Event, RawInput, Vec2};
use std::{cell::Cell, rc::Rc};
use wasm_bindgen::{closure::Closure, JsCast};
use web_sys::{Document, HtmlCanvasElement, MouseEvent, PointerEvent};

/// Owns browser listeners that convert pointer-lock motion into egui input.
pub struct PointerLock {
    canvas: HtmlCanvasElement,
    document: Document,
    motion: Rc<Cell<Vec2>>,
    capture: Closure<dyn FnMut(PointerEvent)>,
    movement: Closure<dyn FnMut(MouseEvent)>,
}

impl PointerLock {
    /// Install listeners that request pointer lock and collect relative motion.
    pub fn install(canvas: HtmlCanvasElement, ctx: &egui::Context) -> Option<Self> {
        let document = canvas.owner_document()?;
        let capture_canvas = canvas.clone();
        let capture_document = document.clone();
        let capture = Closure::<dyn FnMut(PointerEvent)>::new(move |event: PointerEvent| {
            if event.pointer_type() == "mouse"
                && event.button() == 0
                && capture_document.pointer_lock_element().is_none()
            {
                let _ = capture_canvas.focus();
                capture_canvas.request_pointer_lock();
            }
        });
        let motion = Rc::new(Cell::new(Vec2::ZERO));
        let pending = motion.clone();
        let movement_canvas = canvas.clone();
        let movement_document = document.clone();
        let ctx = ctx.clone();
        let movement = Closure::<dyn FnMut(MouseEvent)>::new(move |event: MouseEvent| {
            if locked(&movement_document, &movement_canvas) {
                // Multiple browser events can arrive before egui consumes a frame.
                pending.set(
                    pending.get()
                        + egui::vec2(event.movement_x() as f32, event.movement_y() as f32),
                );
                ctx.request_repaint();
            }
        });
        let lock = Self {
            canvas,
            document,
            motion,
            capture,
            movement,
        };
        lock.canvas
            .add_event_listener_with_callback_and_bool(
                "pointerdown",
                lock.capture.as_ref().unchecked_ref(),
                true,
            )
            .ok()?;
        lock.document
            .add_event_listener_with_callback_and_bool(
                "mousemove",
                lock.movement.as_ref().unchecked_ref(),
                true,
            )
            .ok()?;
        Some(lock)
    }

    /// Whether this canvas currently owns the browser pointer lock.
    pub fn locked(&self) -> bool {
        locked(&self.document, &self.canvas)
    }

    /// Replace stationary pointer events with accumulated relative motion.
    pub fn update_input(&self, ctx: &egui::Context, input: &mut RawInput) {
        let motion = self.motion.replace(Vec2::ZERO);
        if self.locked() {
            // Locked events carry a stationary client position. Feed the desktop
            // gesture adapter relative movement in egui points instead.
            input
                .events
                .retain(|event| !matches!(event, Event::PointerMoved(_)));
            input
                .events
                .push(Event::MouseMoved(motion / ctx.zoom_factor()));
        }
    }
}

impl Drop for PointerLock {
    fn drop(&mut self) {
        let _ = self.canvas.remove_event_listener_with_callback_and_bool(
            "pointerdown",
            self.capture.as_ref().unchecked_ref(),
            true,
        );
        let _ = self.document.remove_event_listener_with_callback_and_bool(
            "mousemove",
            self.movement.as_ref().unchecked_ref(),
            true,
        );
        if self.locked() {
            self.document.exit_pointer_lock();
        }
    }
}

fn locked(document: &Document, canvas: &HtmlCanvasElement) -> bool {
    document
        .pointer_lock_element()
        .is_some_and(|element| element.eq(canvas))
}

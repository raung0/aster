//! Reusable egui painting primitives and focus-aware text helpers.

use super::glow;
use eframe::egui::{self, *};

pub(super) fn white(alpha: f32) -> Color32 {
    Color32::from_white_alpha((alpha.clamp(0., 1.) * 255.) as u8)
}

pub(super) fn black(alpha: f32) -> Color32 {
    Color32::from_black_alpha((alpha.clamp(0., 1.) * 255.) as u8)
}

/// Paint a marquee with the same soft edges wherever text overflows.
pub(super) fn marquee_fade(
    p: &Painter,
    bounds: Rect,
    overflow: f32,
    offset: f32,
    fade: f32,
    mut draw: impl FnMut(&Painter, f32),
) {
    let fade = fade.min(bounds.width() * 0.25).max(1.);
    let left_strength = (offset / fade).clamp(0., 1.);
    let right_strength = ((overflow - offset) / fade).clamp(0., 1.);
    let left = bounds.left() + if left_strength > 0. { fade } else { 0. };
    let right = bounds.right() - if right_strength > 0. { fade } else { 0. };
    let mut strip = |x0: f32, x1: f32, opacity: f32| {
        if x1 > x0 {
            let rect = Rect::from_min_max(pos2(x0, bounds.top()), pos2(x1, bounds.bottom()));
            draw(&p.with_clip_rect(p.clip_rect().intersect(rect)), opacity);
        }
    };
    strip(left, right, 1.);
    const STEPS: usize = 12;
    for (start, end, strength, reverse) in [
        (bounds.left(), left, left_strength, false),
        (right, bounds.right(), right_strength, true),
    ] {
        if strength <= 0. {
            continue;
        }
        for i in 0..STEPS {
            let a = i as f32 / STEPS as f32;
            let b = (i + 1) as f32 / STEPS as f32;
            let mid = (a + b) * 0.5;
            let ramp = if reverse { 1. - mid } else { mid };
            strip(
                start + (end - start) * a,
                start + (end - start) * b,
                1. - strength * (1. - ramp),
            );
        }
    }
}

pub(super) fn focus_glow(p: &Painter, id: Id, focused: bool) -> f32 {
    let ctx = p.ctx();
    let time = ctx.input(|i| i.time);
    let (started, stopped) = ctx.data_mut(|d| {
        let state = d
            .get_temp_mut_or_insert_with::<(f64, Option<f64>)>(id.with("pulse-phase"), || {
                (time, Some(time - 0.16))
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
    let intensity = 0.5 + 0.5 * phase.cos() as f32;
    let fade = stopped.map_or(1., |end| (1. - (time - end) / 0.16).clamp(0., 1.) as f32);
    if focused || fade > 0. {
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
    intensity * fade
}

pub(super) fn label(p: &Painter, pos: Pos2, text: &str, size: f32, alpha: f32, glow: bool) {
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
pub(super) fn label_with_glow_mode(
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
    glow::text(
        p,
        anchor,
        &galley,
        alpha * halo,
        matches!(text, "read more…" | "read less"),
    );
    p.galley(anchor, galley, white(alpha * if glow { 1. } else { 0.92 }));
}

// Player controls use a quieter focus halo than the main navigation.
pub(super) fn player_focus_label(
    p: &Painter,
    pos: Pos2,
    text: &str,
    size: f32,
    alpha: f32,
    focused: bool,
) {
    let color = white(alpha * if focused { 1. } else { 0.72 });
    let galley = p.layout_no_wrap(text.to_owned(), FontId::proportional(size), color);
    let anchor = Align2::LEFT_CENTER.anchor_size(pos, galley.size()).min;
    let halo = focus_glow(p, Id::new(("player-label-glow", text)), focused);
    glow::text(p, anchor, &galley, alpha * 0.25 * halo, false);
    p.galley(anchor, galley, color);
}

// Paint the caret independently of the text layout, at the galley's actual cursor.
pub(super) fn input_text(
    p: &Painter,
    pos: Pos2,
    text: &str,
    size: f32,
    alpha: f32,
    caret: Option<usize>,
) {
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

pub(super) fn centered(p: &Painter, r: Rect, text: &str, size: f32, color: Color32) {
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(size),
        color,
    );
}

pub(super) fn menu_list_offset(ui: &Ui, id: Id, offset: usize) -> f32 {
    ui.ctx().animate_value_with_time(id, offset as f32, 0.18)
}

pub(super) fn list_fade(
    p: &Painter,
    top: f32,
    bottom: f32,
    fade: f32,
    upper: bool,
    lower: bool,
    mut draw: impl FnMut(&Painter, f32),
) {
    // Clip successive horizontal strips with increasing opacity to fade only
    // the rows that cross the top or bottom edge of the scrolling viewport.
    let fade = fade.min((bottom - top).max(0.) * 0.5);
    let clip = p.clip_rect();
    let center_top = top + if upper { fade } else { 0. };
    let center_bottom = bottom - if lower { fade } else { 0. };
    let strip = |y0: f32, y1: f32| {
        p.with_clip_rect(clip.intersect(Rect::from_min_max(
            pos2(clip.left(), y0),
            pos2(clip.right(), y1),
        )))
    };
    draw(&strip(center_top, center_bottom), 1.);
    for i in 0..12 {
        let a = i as f32 / 12.;
        let b = (i + 1) as f32 / 12.;
        if upper {
            draw(&strip(top + fade * a, top + fade * b), (a + b) * 0.5);
        }
        if lower {
            draw(&strip(bottom - fade * b, bottom - fade * a), (a + b) * 0.5);
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct MenuListWindow {
    ui: Id,
    key: &'static str,
    pub(super) len: usize,
    pub(super) offset: usize,
    pub(super) count: usize,
}
impl MenuListWindow {
    pub(super) fn id(self, row: usize) -> Id {
        self.ui.with((self.key, row))
    }

    pub(super) fn neighbor(self, selected: Id, down: bool) -> Option<usize> {
        let row = (self.offset..(self.offset + self.count).min(self.len))
            .find(|&row| self.id(row) == selected)?;
        if down {
            (row + 1 < self.len).then_some(row + 1)
        } else {
            row.checked_sub(1)
        }
    }

    pub(super) fn reveal(self, row: usize) -> usize {
        // Keep a neighboring row visible around the selection when possible.
        let margin = usize::from(self.count >= 3);
        self.offset
            .clamp(
                (row + 1 + margin).saturating_sub(self.count),
                row.saturating_sub(margin),
            )
            .min(self.len.saturating_sub(self.count))
    }
}

/// Keep the current menu-list window in gesture focus and clamp its offset.
pub(super) fn menu_list_window(
    ui: &Ui,
    key: &'static str,
    len: usize,
    count: usize,
    offset: usize,
) -> usize {
    let offset = offset.min(len.saturating_sub(count.max(1)));
    if count > 0 && len > count {
        ui.ctx().data_mut(|d| {
            let focus = d.get_temp_mut_or_default::<GestureFocus>(GestureFocus::id());
            if focus.enabled {
                focus.menu_list = Some(MenuListWindow {
                    ui: ui.id(),
                    key,
                    len,
                    offset,
                    count,
                });
            }
        });
    }
    offset
}

#[derive(Clone, Default)]
pub(super) struct GestureFocus {
    pub(super) targets: Vec<(Id, Rect)>,
    pub(super) menu_list: Option<MenuListWindow>,
    pub(super) keyboard_point: Option<Pos2>,
    pub(super) selected: Option<Id>,
    pub(super) activate: bool,
    pub(super) enabled: bool,
    #[cfg(target_arch = "wasm32")]
    pub(super) direct_pointer: bool,
}
impl GestureFocus {
    pub(super) fn id() -> Id {
        Id::new("gesture-focus")
    }
}

pub(super) struct GestureHit {
    focused: bool,
    activated: bool,
}
impl GestureHit {
    pub(super) fn hovered(&self) -> bool {
        self.focused
    }
    pub(super) fn clicked(&self) -> bool {
        self.activated
    }
}

pub(super) fn hit(ui: &mut Ui, r: Rect, id: impl std::hash::Hash) -> GestureHit {
    let id = ui.id().with(id);
    let key = GestureFocus::id();
    #[cfg(target_arch = "wasm32")]
    let (pointer_pos, pressed) = ui.input(|input| {
        (
            input.pointer.interact_pos(),
            input.pointer.button_pressed(PointerButton::Primary),
        )
    });
    ui.ctx().data_mut(|d| {
        let f = d.get_temp_mut_or_default::<GestureFocus>(key);
        if f.enabled {
            f.targets.push((id, r));
            if f.selected.is_none() {
                f.selected = Some(id);
            }
        }
        let focused = f.enabled && f.selected == Some(id);
        let activated = focused && f.activate;
        #[cfg(target_arch = "wasm32")]
        let (focused, activated) = if f.enabled
            && f.direct_pointer
            && pointer_pos.is_some_and(|pos| r.intersect(ui.clip_rect()).contains(pos))
        {
            if pressed {
                f.selected = Some(id);
            }
            (true, activated || pressed)
        } else {
            (focused, activated)
        };
        if activated {
            f.activate = false;
        }
        GestureHit { focused, activated }
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn row(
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

// Keyboard focus uses contrast rather than the navigation text halo.
pub(super) fn keyboard_key(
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

pub(super) fn gradient(p: &Painter, r: Rect, left: Color32, right: Color32, horizontal: bool) {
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

pub(super) fn tex_cover(p: &Painter, r: Rect, t: &TextureHandle, alpha: f32) {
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

pub(super) fn tex_fit(p: &Painter, r: Rect, t: &TextureHandle, alpha: f32) {
    let size = t.size_vec2();
    let scale = (r.width() / size.x.max(1.)).min(r.height() / size.y.max(1.));
    p.image(
        t.id(),
        Rect::from_center_size(r.center(), size * scale),
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        white(alpha),
    );
}

/// Paint the watched indicator using the shared playback check icon.
pub(super) fn watched_check(p: &Painter, center: Pos2, size: f32, alpha: f32) {
    super::playback::lucide_player_icon(p, center, size, "check", white(alpha));
}

/// Paint playback progress as a partial circular ring.
pub(super) fn resume_ring(
    p: &Painter,
    center: Pos2,
    radius: f32,
    item: &crate::jellyfin::Item,
    alpha: f32,
) {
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

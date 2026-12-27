use eframe::egui::{self, *};
use std::collections::{HashMap, HashSet};

pub(super) fn white(alpha: f32) -> Color32 {
    Color32::from_white_alpha((alpha.clamp(0., 1.) * 255.) as u8)
}
pub(super) fn black(alpha: f32) -> Color32 {
    Color32::from_black_alpha((alpha.clamp(0., 1.) * 255.) as u8)
}
// Penpot shadow: offset (0, 0), blur 4, spread 2, white at 70%.
// Rasterize the existing egui glyph quads into one mask, not overlapping text draws.
type GlowCache = HashMap<(String, u32, u32), (TextureHandle, Rect, web_time::Instant)>;
const GLOW_CACHE_LIMIT: usize = 256;
type GlowPending = HashSet<(String, u32, u32)>;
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
    crate::platform::background(move || {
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
            cache.insert(key.clone(), (texture, rect, web_time::Instant::now()));
            d.get_temp_mut_or_default::<GlowPending>(glow_pending_id())
                .remove(&key);
        });
        ctx.request_repaint();
    });
    None
}
// Animate opacity only; the cached blur geometry remains unchanged.
pub(super) fn focus_glow(p: &Painter, id: Id, focused: bool) -> f32 {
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

    pub(super) fn hidden_neighbor(self, selected: Id, down: bool) -> Option<usize> {
        let end = self.offset + self.count;
        if down && end < self.len && selected == self.id(end - 1) {
            Some(end)
        } else if !down && self.offset > 0 && selected == self.id(self.offset) {
            Some(self.offset - 1)
        } else {
            None
        }
    }

    pub(super) fn reveal(self, row: usize) -> usize {
        let margin = usize::from(self.key == "episode" && self.count >= 3);
        self.offset
            .clamp(
                (row + 1 + margin).saturating_sub(self.count),
                row.saturating_sub(margin),
            )
            .min(self.len.saturating_sub(self.count))
    }
}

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

pub(super) fn retain_glow_textures(ctx: &Context, textures: &mut Vec<TextureHandle>) {
    ctx.data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<GlowCache>(glow_cache_id());
        textures.extend(cache.values().map(|(texture, _, _)| texture.clone()));
    });
}

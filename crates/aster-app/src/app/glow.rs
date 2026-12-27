//! Shared glow drawing helpers and cached paint callback replay.

use eframe::egui::{self, epaint::PaintCallback, *};
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

#[cfg(not(target_arch = "wasm32"))]
#[path = "glow/wgpu.rs"]
mod backend;
#[cfg(target_arch = "wasm32")]
#[path = "glow/webgl.rs"]
mod backend;

pub(crate) use backend::init;

struct Quad {
    rect: Rect,
    uv: Rect,
}

struct Glow {
    rows: Vec<Vec<Quad>>,
    bounds: Rect,
    origin: Pos2,
    texture: TextureId,
    blur_step: f32,
    spread: f32,
    mask_strength: f32,
    alpha: f32,
    painter_opacity: f32,
    font_mask: bool,
}

// Saved scenes hold opaque egui callbacks. Keep their geometry accessible so
// replay can apply the scene's opacity as well as its transformed viewport.
type SceneGlows = HashMap<usize, Weak<Glow>>;

fn scene_glows_id() -> Id {
    Id::new("shader-glows")
}

fn callback_key(callback: &PaintCallback) -> usize {
    Arc::as_ptr(&callback.callback).cast::<()>() as usize
}

// Scene snapshots retain callbacks beyond the frame that created them.
// Keep only weak glow data and discard entries after the callback is gone.
pub(super) fn prune(ctx: &Context) {
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<SceneGlows>(scene_glows_id())
            .retain(|_, glow| glow.strong_count() > 0);
    });
}

pub(super) fn replay(p: &Painter, callback: &PaintCallback) -> bool {
    let glow = p.ctx().data_mut(|data| {
        data.get_temp_mut_or_default::<SceneGlows>(scene_glows_id())
            .get(&callback_key(callback))?
            .upgrade()
    });
    let Some(glow) = glow else {
        return false;
    };
    if let Some(callback) = backend::callback(p, callback.rect, glow, p.opacity()) {
        p.add(callback);
    }
    true
}

impl Glow {
    fn draw(mut self, p: &Painter) {
        self.painter_opacity = p.opacity();
        if self.alpha * self.painter_opacity <= 0.001 || self.rows.is_empty() {
            return;
        }
        let bounds = self.bounds.translate(self.origin.to_vec2());
        if !bounds.intersects(p.clip_rect()) {
            return;
        }
        let glow = Arc::new(self);
        if let Some(callback) = backend::callback(p, bounds, glow.clone(), 1.) {
            p.ctx().data_mut(|data| {
                data.get_temp_mut_or_default::<SceneGlows>(scene_glows_id())
                    .insert(callback_key(&callback), Arc::downgrade(&glow));
            });
            p.add(callback);
        }
    }

    // Clip position, mask UV and bounds, filter and compositing parameters,
    // and atlas offsets and bounds for neighboring glyphs.
    const VERTEX_FLOATS: usize = 29;
    const STRIDE: usize = Self::VERTEX_FLOATS * size_of::<f32>();

    fn vertices(&self, info: &PaintCallbackInfo, opacity: f32) -> Vec<f32> {
        let viewport = info.viewport_in_pixels();
        if viewport.width_px == 0 || viewport.height_px == 0 {
            return Vec::new();
        }
        let scale = info.viewport.width() / self.bounds.width();
        let top_left = pos2(viewport.left_px as f32, viewport.top_px as f32);
        let size = vec2(viewport.width_px as f32, viewport.height_px as f32);
        let clip_axes = vec2(2., -2.) / size;
        let clip_origin =
            (info.viewport.min * info.pixels_per_point - top_left) * clip_axes + vec2(-1., 1.);
        let clip_scale = clip_axes * (scale * info.pixels_per_point);
        let padding = self.blur_step * 3. + self.spread + 1.;
        let mut vertices = Vec::new();
        for row in &self.rows {
            let vertical_bounds = row
                .iter()
                .fold(Rect::NOTHING, |bounds, glyph| bounds.union(glyph.rect))
                .expand(padding);
            for (index, quad) in row.iter().enumerate() {
                let previous = index.checked_sub(1).map(|previous| &row[previous]);
                let next = row.get(index + 1);
                let center = quad.rect.center().x;
                let mut outer = previous
                    .into_iter()
                    .chain(next)
                    .fold(quad.rect, |bounds, glyph| bounds.union(glyph.rect))
                    .expand(padding);
                outer.min.y = vertical_bounds.min.y;
                outer.max.y = vertical_bounds.max.y;
                // Disjoint strips allow each fragment to merge the nearby glyph masks
                // before filtering and compositing the halo once.
                if let Some(previous) = previous {
                    outer.min.x = outer.min.x.max((previous.rect.center().x + center) * 0.5);
                }
                if let Some(next) = next {
                    outer.max.x = outer.max.x.min((center + next.rect.center().x) * 0.5);
                }
                if outer.is_positive() {
                    self.push_quad(
                        &mut vertices,
                        quad,
                        [previous, next],
                        outer,
                        (clip_origin, clip_scale),
                        opacity,
                    );
                }
            }
        }
        vertices
    }

    fn push_quad(
        &self,
        vertices: &mut Vec<f32>,
        quad: &Quad,
        neighbors: [Option<&Quad>; 2],
        outer: Rect,
        (clip_origin, clip_scale): (Vec2, Vec2),
        opacity: f32,
    ) {
        let uv_scale = quad.uv.size() / quad.rect.size();
        let blur_step = uv_scale * self.blur_step;
        let spread = uv_scale * self.spread;
        let [left, right] = neighbors.map(|neighbor| {
            neighbor.map_or([0.; 6], |neighbor| {
                let offset =
                    neighbor.uv.min - quad.uv.min - (neighbor.rect.min - quad.rect.min) * uv_scale;
                [
                    offset.x,
                    offset.y,
                    neighbor.uv.min.x,
                    neighbor.uv.min.y,
                    neighbor.uv.max.x,
                    neighbor.uv.max.y,
                ]
            })
        });
        for pos in [
            outer.left_top(),
            outer.right_top(),
            outer.left_bottom(),
            outer.left_bottom(),
            outer.right_top(),
            outer.right_bottom(),
        ] {
            let clip = clip_origin + (pos - self.bounds.min) * clip_scale;
            let uv = quad.uv.min + (pos - quad.rect.min) * uv_scale;
            vertices.extend([
                clip.x,
                clip.y,
                uv.x,
                uv.y,
                (pos.x - outer.min.x) / outer.width(),
                quad.uv.min.x,
                quad.uv.min.y,
                quad.uv.max.x,
                quad.uv.max.y,
                blur_step.x,
                blur_step.y,
                spread.x,
                spread.y,
                self.mask_strength,
                self.alpha,
                self.painter_opacity * opacity,
                self.font_mask as u8 as f32,
                left[0],
                left[1],
                right[0],
                right[1],
                left[2],
                left[3],
                left[4],
                left[5],
                right[2],
                right[3],
                right[4],
                right[5],
            ]);
        }
    }
}

/// Build glow quads from each glyph's atlas rectangle and draw the result.
pub(super) fn text(p: &Painter, anchor: Pos2, galley: &egui::Galley, alpha: f32, compact: bool) {
    if alpha * p.opacity() <= 0.001 {
        return;
    }
    let (blur_step, spread) = if compact { (1.2, 0.5) } else { (2., 2.) };
    let mut rows = Vec::new();
    for row in &galley.rows {
        let mut quads = Vec::new();
        let vertices = &row.visuals.mesh.vertices[row.visuals.glyph_vertex_range.clone()];
        for glyph in vertices.chunks_exact(4) {
            let mut rect = Rect::NOTHING;
            let mut uv = Rect::NOTHING;
            for vertex in glyph {
                rect.extend_with(vertex.pos);
                uv.extend_with(vertex.uv);
            }
            if rect.is_positive() && uv.is_positive() {
                quads.push(Quad { rect, uv });
            }
        }
        if !quads.is_empty() {
            quads.sort_by(|first, second| first.rect.center().x.total_cmp(&second.rect.center().x));
            rows.push(quads);
        }
    }
    Glow {
        rows,
        bounds: galley.mesh_bounds.expand(blur_step * 3. + spread + 1.),
        origin: anchor,
        texture: TextureId::default(),
        blur_step,
        spread,
        mask_strength: if compact { 0.35 } else { 0.7 },
        alpha,
        painter_opacity: 1.,
        font_mask: true,
    }
    .draw(p);
}

/// Draw a halo around the alpha mask of an icon texture.
pub(super) fn icon(p: &Painter, rect: Rect, texture: &TextureHandle, alpha: f32) {
    let [width, height] = texture.size();
    let points_per_texel = rect.width() / width as f32;
    let blur_step = 8. * points_per_texel;
    let spread = 8. * points_per_texel;
    let local_rect = Rect::from_min_size(Pos2::ZERO, rect.size());
    Glow {
        rows: vec![vec![Quad {
            rect: local_rect,
            uv: Rect::from_min_max(Pos2::ZERO, pos2(width as f32, height as f32)),
        }]],
        bounds: local_rect.expand(blur_step * 3. + spread + 1.),
        origin: rect.min,
        texture: texture.id(),
        blur_step,
        spread,
        mask_strength: 0.7,
        alpha,
        painter_opacity: 1.,
        font_mask: false,
    }
    .draw(p);
}

fn vertex_bytes(vertices: &[f32]) -> &[u8] {
    // SAFETY: f32 has no padding and the byte slice borrows the same initialized allocation.
    unsafe { std::slice::from_raw_parts(vertices.as_ptr().cast(), std::mem::size_of_val(vertices)) }
}

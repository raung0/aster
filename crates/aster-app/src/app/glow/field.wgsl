struct Glyph {
    rect: vec4f,
    uv: vec4f,
};

struct Field {
    // Width, height, glyph count, and whether the source is the font atlas.
    dimensions: vec4f,
    // Grid spacing and spread, in logical points.
    sampling: vec4f,
};

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> field: Field;
@group(0) @binding(3) var<storage, read> glyphs: array<Glyph>;
@group(0) @binding(4) var<storage, read_write> coverage: array<f32>;
@group(0) @binding(5) var<storage, read_write> horizontal: array<f32>;

fn sample_glyph(point: vec2f, glyph: Glyph, atlas_size: vec2f) -> f32 {
    let position = (point - glyph.rect.xy) / (glyph.rect.zw - glyph.rect.xy);
    let uv = mix(glyph.uv.xy, glyph.uv.zw, position);
    let safe_uv = clamp(uv, glyph.uv.xy + 0.5, glyph.uv.zw - 0.5);
    let edge = clamp(min(uv - glyph.uv.xy, glyph.uv.zw - uv) + 0.5, vec2f(0.0), vec2f(1.0));
    return textureSampleLevel(source, source_sampler, safe_uv / atlas_size, 0.0).a * edge.x * edge.y;
}

@compute @workgroup_size(8, 8)
fn spread(@builtin(global_invocation_id) id: vec3u) {
    let dimensions = vec2u(field.dimensions.xy);
    if any(id.xy >= dimensions) {
        return;
    }
    let point = (vec2f(id.xy) + 0.5) * field.sampling.x;
    let radius = field.sampling.y;
    let font_mask = field.dimensions.w > 0.5;
    // Sample a nine-point neighborhood to expand mask coverage before blurring.
    let diagonal = select(radius, radius * 0.70710678, font_mask);
    let atlas_size = vec2f(textureDimensions(source));
    var alpha = 0.0;
    for (var index = 0u; index < u32(field.dimensions.z); index++) {
        let glyph = glyphs[index];
        // Layout items only contribute within the reach of the spread kernel.
        let margin = radius + 0.5 * (glyph.rect.zw - glyph.rect.xy) / (glyph.uv.zw - glyph.uv.xy);
        if any(point < glyph.rect.xy - margin) || any(point > glyph.rect.zw + margin) {
            continue;
        }
        alpha = max(alpha, sample_glyph(point, glyph, atlas_size));
        alpha = max(alpha, sample_glyph(point + vec2f(radius, 0.0), glyph, atlas_size));
        alpha = max(alpha, sample_glyph(point - vec2f(radius, 0.0), glyph, atlas_size));
        alpha = max(alpha, sample_glyph(point + vec2f(0.0, radius), glyph, atlas_size));
        alpha = max(alpha, sample_glyph(point - vec2f(0.0, radius), glyph, atlas_size));
        alpha = max(alpha, sample_glyph(point + vec2f(diagonal, diagonal), glyph, atlas_size));
        alpha = max(alpha, sample_glyph(point - vec2f(diagonal, diagonal), glyph, atlas_size));
        alpha = max(alpha, sample_glyph(point + vec2f(diagonal, -diagonal), glyph, atlas_size));
        alpha = max(alpha, sample_glyph(point - vec2f(diagonal, -diagonal), glyph, atlas_size));
    }
    // Font atlas alpha is gamma-shaped; compensate it before the blur passes.
    coverage[id.y * dimensions.x + id.x] = select(alpha, pow(alpha, 1.0 / 0.55), font_mask);
}

const weights = array<f32, 13>(
    0.00221820, 0.00877313, 0.02702316, 0.06482519, 0.12110939, 0.17621312,
    0.19967563,
    0.17621312, 0.12110939, 0.06482519, 0.02702316, 0.00877313, 0.00221820,
);

// Apply the same 13-tap kernel in two passes to avoid a 13×13 convolution.
@compute @workgroup_size(8, 8)
fn blur_horizontal(@builtin(global_invocation_id) id: vec3u) {
    let dimensions = vec2u(field.dimensions.xy);
    if any(id.xy >= dimensions) {
        return;
    }
    let row = id.y * dimensions.x;
    var sum = 0.0;
    for (var i = 0; i < 13; i++) {
        let x = i32(id.x) + i - 6;
        // Truncate at the image boundary instead of sampling beyond the field.
        if x >= 0 && x < i32(dimensions.x) {
            sum += coverage[row + u32(x)] * weights[i];
        }
    }
    horizontal[row + id.x] = sum;
}

@compute @workgroup_size(8, 8)
fn blur_vertical(@builtin(global_invocation_id) id: vec3u) {
    let dimensions = vec2u(field.dimensions.xy);
    if any(id.xy >= dimensions) {
        return;
    }
    var sum = 0.0;
    for (var i = 0; i < 13; i++) {
        let y = i32(id.y) + i - 6;
        if y >= 0 && y < i32(dimensions.y) {
            sum += horizontal[u32(y) * dimensions.x + id.x] * weights[i];
        }
    }
    coverage[id.y * dimensions.x + id.x] = sum;
}

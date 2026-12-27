struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) uv: vec3f,
    @location(1) bounds: vec4f,
    @location(2) filter_step: vec4f,
    @location(3) compositing: vec4f,
    @location(4) neighbor_offsets: vec4f,
    @location(5) left_bounds: vec4f,
    @location(6) right_bounds: vec4f,
};

@vertex
fn vertex(
    @location(0) position: vec2f,
    @location(1) uv: vec3f,
    @location(2) bounds: vec4f,
    @location(3) filter_step: vec4f,
    @location(4) compositing: vec4f,
    @location(5) neighbor_offsets: vec4f,
    @location(6) left_bounds: vec4f,
    @location(7) right_bounds: vec4f,
) -> VertexOutput {
    return VertexOutput(
        vec4f(position, 0.0, 1.0), uv, bounds, filter_step, compositing,
        neighbor_offsets, left_bounds, right_bounds,
    );
}

@group(0) @binding(0) var mask: texture_2d<f32>;
@group(0) @binding(1) var mask_sampler: sampler;

fn mask_alpha(uv: vec2f, bounds: vec4f, size: vec2f) -> f32 {
    // Confine bilinear samples to this glyph's portion of the atlas.
    if bounds.x >= bounds.z || any(uv <= bounds.xy - 0.5) || any(uv >= bounds.zw + 0.5) {
        return 0.0;
    }
    let safe_uv = clamp(uv, bounds.xy + 0.5, bounds.zw - 0.5);
    let edge = clamp(min(uv - bounds.xy, bounds.zw - uv) + 0.5, vec2f(0.0), vec2f(1.0));
    return textureSampleLevel(mask, mask_sampler, safe_uv / size, 0.0).a * edge.x * edge.y;
}

// Each row is sampled once, then reused by the five neighboring dilation rows.
// A two-sample border supplies the spread beyond the eleven blur taps.
fn mask_row(input: VertexOutput, v: f32, step: f32, size: vec2f, neighbor_mix: vec2f) -> array<f32, 15> {
    var row: array<f32, 15>;
    let origin = input.uv.x - 7.0 * step;
    for (var x = 0; x < 15; x++) {
        let uv = vec2f(origin + f32(x) * step, v);
        var coverage = mask_alpha(uv, input.bounds, size);
        if neighbor_mix.x > 0.0 {
            let left_uv = uv + input.neighbor_offsets.xy;
            let left_coverage = mask_alpha(left_uv, input.left_bounds, size);
            coverage = max(coverage, neighbor_mix.x * left_coverage);
        }
        if neighbor_mix.y > 0.0 {
            let right_uv = uv + input.neighbor_offsets.zw;
            let right_coverage = mask_alpha(right_uv, input.right_bounds, size);
            coverage = max(coverage, neighbor_mix.y * right_coverage);
        }
        row[x] = coverage;
    }
    return row;
}

fn bilinear(a: f32, b: f32, c: f32, d: f32, t: f32) -> f32 {
    return mix(mix(a, b, t), mix(c, d, t), t);
}

fn glow_alpha(input: VertexOutput) -> f32 {
    let size = vec2f(textureDimensions(mask));
    // Keep the half-sigma spacing through the visible part of the ramp.
    // The outermost half-sigma pair carries less than half a percent of the weight.
    let weights = array<f32, 11>(
        0.01099133, 0.02702316, 0.06482519, 0.12110939, 0.17621312,
        0.19967563,
        0.17621312, 0.12110939, 0.06482519, 0.02702316, 0.01099133,
    );
    let font_mask = input.compositing.w > 0.5;
    let step = input.filter_step.xy * 0.5;
    let radius = input.filter_step.z / step.x;
    let compact = radius < 1.0;
    let diagonal = radius * 0.70710678;
    let neighbor_mix = smoothstep(vec2f(0.0), vec2f(0.35), vec2f(1.0 - input.uv.z, input.uv.z));
    let origin = input.uv.y - 7.0 * step.y;
    var top = mask_row(input, origin, step.x, size, neighbor_mix);
    var above = mask_row(input, origin + step.y, step.x, size, neighbor_mix);
    var middle = mask_row(input, origin + 2.0 * step.y, step.x, size, neighbor_mix);
    var below = mask_row(input, origin + 3.0 * step.y, step.x, size, neighbor_mix);
    var sum = 0.0;
    for (var y = 0; y < 11; y++) {
        let bottom = mask_row(input, origin + (f32(y) + 4.0) * step.y, step.x, size, neighbor_mix);
        var row_sum = 0.0;
        for (var x = 0; x < 11; x++) {
            let center = middle[x + 2];
            var coverage = max(center, max(max(middle[x], middle[x + 4]), max(top[x + 2], bottom[x + 2])));
            if compact {
                let axial = max(max(middle[x + 1], middle[x + 3]), max(above[x + 2], below[x + 2]));
                coverage = max(center, mix(center, axial, radius));
                coverage = max(coverage, bilinear(center, middle[x + 1], above[x + 2], above[x + 1], diagonal));
                coverage = max(coverage, bilinear(center, middle[x + 3], above[x + 2], above[x + 3], diagonal));
                coverage = max(coverage, bilinear(center, middle[x + 1], below[x + 2], below[x + 1], diagonal));
                coverage = max(coverage, bilinear(center, middle[x + 3], below[x + 2], below[x + 3], diagonal));
            } else if font_mask {
                let t = diagonal - 1.0;
                coverage = max(coverage, bilinear(above[x + 1], above[x], top[x + 1], top[x], t));
                coverage = max(coverage, bilinear(above[x + 3], above[x + 4], top[x + 3], top[x + 4], t));
                coverage = max(coverage, bilinear(below[x + 1], below[x], bottom[x + 1], bottom[x], t));
                coverage = max(coverage, bilinear(below[x + 3], below[x + 4], bottom[x + 3], bottom[x + 4], t));
            } else {
                coverage = max(coverage, max(max(top[x], top[x + 4]), max(bottom[x], bottom[x + 4])));
            }
            // The font renderer uploads coverage raised to 0.55. Blur the original coverage.
            row_sum += select(coverage, pow(coverage, 1.0 / 0.55), font_mask) * weights[x];
        }
        sum += row_sum * weights[y];
        top = above;
        above = middle;
        middle = below;
        below = bottom;
    }
    return sum * input.compositing.x;
}

@fragment
fn gamma(input: VertexOutput) -> @location(0) vec4f {
    return composite(glow_alpha(input), input.compositing.y, input.compositing.z, input.position.xy);
}

@fragment
fn linear(input: VertexOutput) -> @location(0) vec4f {
    return linear_color(composite(glow_alpha(input), input.compositing.y, input.compositing.z, input.position.xy));
}

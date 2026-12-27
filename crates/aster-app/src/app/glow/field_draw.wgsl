struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) grid: vec2f,
    @location(1) compositing: vec3f,
};

@vertex
fn vertex(
    @location(0) position: vec2f,
    @location(1) grid: vec2f,
    @location(2) compositing: vec3f,
) -> VertexOutput {
    return VertexOutput(vec4f(position, 0.0, 1.0), grid, compositing);
}

@group(0) @binding(0) var<storage, read> coverage: array<f32>;
@group(0) @binding(1) var<uniform> dimensions: vec4f;

fn sample_glow(grid: vec2f) -> f32 {
    let limit = vec2u(dimensions.xy) - 1u;
    let point = clamp(grid - 0.5, vec2f(0.0), vec2f(limit));
    let lo = vec2u(point);
    let hi = min(lo + 1u, limit);
    let blend = fract(point);
    let stride = u32(dimensions.x);
    let upper = mix(coverage[lo.y * stride + lo.x], coverage[lo.y * stride + hi.x], blend.x);
    let lower = mix(coverage[hi.y * stride + lo.x], coverage[hi.y * stride + hi.x], blend.x);
    return mix(upper, lower, blend.y);
}

fn glow_color(input: VertexOutput) -> vec4f {
    return composite(
        sample_glow(input.grid) * input.compositing.x, input.compositing.y,
        input.compositing.z, input.position.xy,
    );
}

@fragment
fn gamma(input: VertexOutput) -> @location(0) vec4f {
    return glow_color(input);
}

@fragment
fn linear(input: VertexOutput) -> @location(0) vec4f {
    return linear_color(glow_color(input));
}

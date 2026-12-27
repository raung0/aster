fn srgb(value: f32) -> f32 {
    return select(12.92 * value, 1.055 * pow(value, 1.0 / 2.4) - 0.055, value > 0.0031308);
}

fn composite(mask_alpha: f32, tint: f32, opacity: f32, position: vec2f) -> vec4f {
    // Match egui's white-alpha image and tint, whose RGB values are sRGB-encoded
    // separately before multiplication. The alpha channel remains linear.
    let tint_alpha = clamp(tint, 0.0, 1.0);
    let rgb = srgb(mask_alpha) * srgb(tint_alpha) * opacity;
    // Break up 8-bit bands in the dim outer ramp without lifting transparent pixels.
    let noise = fract(52.9829189 * fract(dot(position, vec2f(0.06711056, 0.00583715))));
    let dithered = max(0.0, rgb + (noise - 0.5) * min(rgb, 0.95 / 255.0));
    return vec4f(vec3f(dithered), mask_alpha * tint_alpha * opacity);
}

fn linear_color(color: vec4f) -> vec4f {
    let rgb = select(color.r / 12.92, pow((color.r + 0.055) / 1.055, 2.4), color.r > 0.04045);
    return vec4f(vec3f(rgb), color.a);
}

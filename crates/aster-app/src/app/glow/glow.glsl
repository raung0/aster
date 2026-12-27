precision highp float;

#ifdef MODERN
    #define ATTRIBUTE in
    #define SAMPLE texture
    #ifdef VERTEX
        #define VARYING out
    #else
        #define VARYING in
        out vec4 fragment_color;
        #define OUTPUT fragment_color
    #endif
#else
    #define ATTRIBUTE attribute
    #define VARYING varying
    #define SAMPLE texture2D
    #define OUTPUT gl_FragColor
#endif

VARYING vec3 mask_uv;
VARYING vec4 mask_bounds;
VARYING vec4 mask_step;
VARYING vec4 mask_compositing;
VARYING vec4 mask_neighbor_offsets;
VARYING vec4 mask_left_bounds;
VARYING vec4 mask_right_bounds;

#ifdef VERTEX
ATTRIBUTE vec2 position;
ATTRIBUTE vec3 uv;
ATTRIBUTE vec4 bounds;
ATTRIBUTE vec4 filter_step;
ATTRIBUTE vec4 compositing;
ATTRIBUTE vec4 neighbor_offsets;
ATTRIBUTE vec4 left_bounds;
ATTRIBUTE vec4 right_bounds;

void main() {
    gl_Position = vec4(position, 0.0, 1.0);
    mask_uv = uv;
    mask_bounds = bounds;
    mask_step = filter_step;
    mask_compositing = compositing;
    mask_neighbor_offsets = neighbor_offsets;
    mask_left_bounds = left_bounds;
    mask_right_bounds = right_bounds;
}
#else
uniform sampler2D mask;
uniform vec2 mask_size;

float mask_alpha(vec2 uv, vec4 bounds) {
    // Confine bilinear samples to this glyph's portion of the atlas.
    if (bounds.x >= bounds.z || any(lessThanEqual(uv, bounds.xy - 0.5)) ||
        any(greaterThanEqual(uv, bounds.zw + 0.5))) {
        return 0.0;
    }
    vec2 safe_uv = clamp(uv, bounds.xy + 0.5, bounds.zw - 0.5);
    vec2 edge = clamp(min(uv - bounds.xy, bounds.zw - uv) + 0.5, 0.0, 1.0);
    return SAMPLE(mask, safe_uv / mask_size).a * edge.x * edge.y;
}

// Each row is sampled once, then reused by the five neighboring dilation rows.
void mask_row(float v, float step, vec2 neighbor_mix, out float row[15]) {
    float origin = mask_uv.x - 7.0 * step;
    for (int x = 0; x < 15; x++) {
        vec2 uv = vec2(origin + float(x) * step, v);
        float coverage = mask_alpha(uv, mask_bounds);
        if (neighbor_mix.x > 0.0) {
            coverage = max(coverage, neighbor_mix.x * mask_alpha(uv + mask_neighbor_offsets.xy, mask_left_bounds));
        }
        if (neighbor_mix.y > 0.0) {
            coverage = max(coverage, neighbor_mix.y * mask_alpha(uv + mask_neighbor_offsets.zw, mask_right_bounds));
        }
        row[x] = coverage;
    }
}

float bilinear(float a, float b, float c, float d, float t) {
    return mix(mix(a, b, t), mix(c, d, t), t);
}

float gaussian_weight(int index) {
    int distance = index > 5 ? index - 5 : 5 - index;
    if (distance == 0) return 0.19967563;
    if (distance == 1) return 0.17621312;
    if (distance == 2) return 0.12110939;
    if (distance == 3) return 0.06482519;
    if (distance == 4) return 0.02702316;
    return 0.01099133;
}

float srgb(float value) {
    return value <= 0.0031308 ? 12.92 * value : 1.055 * pow(value, 1.0 / 2.4) - 0.055;
}

void main() {
    bool font_mask = mask_compositing.w > 0.5;
    vec2 step = mask_step.xy * 0.5;
    float radius = mask_step.z / step.x;
    bool compact = radius < 1.0;
    float diagonal = radius * 0.70710678;
    vec2 neighbor_mix = smoothstep(0.0, 0.35, vec2(1.0 - mask_uv.z, mask_uv.z));
    float origin = mask_uv.y - 7.0 * step.y;
    float top[15], above[15], middle[15], below[15], bottom[15];
    mask_row(origin, step.x, neighbor_mix, top);
    mask_row(origin + step.y, step.x, neighbor_mix, above);
    mask_row(origin + 2.0 * step.y, step.x, neighbor_mix, middle);
    mask_row(origin + 3.0 * step.y, step.x, neighbor_mix, below);
    float sum = 0.0;
    for (int y = 0; y < 11; y++) {
        mask_row(origin + (float(y) + 4.0) * step.y, step.x, neighbor_mix, bottom);
        float row_sum = 0.0;
        for (int x = 0; x < 11; x++) {
            float center = middle[x + 2];
            float coverage = max(center, max(max(middle[x], middle[x + 4]), max(top[x + 2], bottom[x + 2])));
            if (compact) {
                float axial = max(max(middle[x + 1], middle[x + 3]), max(above[x + 2], below[x + 2]));
                coverage = max(center, mix(center, axial, radius));
                coverage = max(coverage, bilinear(center, middle[x + 1], above[x + 2], above[x + 1], diagonal));
                coverage = max(coverage, bilinear(center, middle[x + 3], above[x + 2], above[x + 3], diagonal));
                coverage = max(coverage, bilinear(center, middle[x + 1], below[x + 2], below[x + 1], diagonal));
                coverage = max(coverage, bilinear(center, middle[x + 3], below[x + 2], below[x + 3], diagonal));
            } else if (font_mask) {
                float t = diagonal - 1.0;
                coverage = max(coverage, bilinear(above[x + 1], above[x], top[x + 1], top[x], t));
                coverage = max(coverage, bilinear(above[x + 3], above[x + 4], top[x + 3], top[x + 4], t));
                coverage = max(coverage, bilinear(below[x + 1], below[x], bottom[x + 1], bottom[x], t));
                coverage = max(coverage, bilinear(below[x + 3], below[x + 4], bottom[x + 3], bottom[x + 4], t));
            } else {
                coverage = max(coverage, max(max(top[x], top[x + 4]), max(bottom[x], bottom[x + 4])));
            }
            // The font renderer uploads coverage raised to 0.55. Blur the original coverage.
            row_sum += (font_mask ? pow(coverage, 1.0 / 0.55) : coverage) * gaussian_weight(x);
        }
        sum += row_sum * gaussian_weight(y);
        for (int x = 0; x < 15; x++) {
            top[x] = above[x];
            above[x] = middle[x];
            middle[x] = below[x];
            below[x] = bottom[x];
        }
    }
    // Match egui's white-alpha image and tint, including sRGB RGB and linear alpha.
    float mask_coverage = sum * mask_compositing.x;
    float tint_coverage = clamp(mask_compositing.y, 0.0, 1.0);
    float rgb = srgb(mask_coverage) * srgb(tint_coverage) * mask_compositing.z;
    // Break up 8-bit bands in the dim outer ramp without lifting transparent pixels.
    float noise = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
    float dithered = max(0.0, rgb + (noise - 0.5) * min(rgb, 0.95 / 255.0));
    OUTPUT = vec4(vec3(dithered), mask_coverage * tint_coverage * mask_compositing.z);
}
#endif

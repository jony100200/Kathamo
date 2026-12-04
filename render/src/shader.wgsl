// Kolpona UI shader: one pipeline, three primitive modes, all anti-aliased.
//   mode 0: rounded rectangle with inset border (signed distance field)
//   mode 1: coverage mask from the glyph/icon atlas, tinted
//   mode 2: thick line segment with round caps (segment distance)
// Coordinates are logical points; `aa` is the size of one physical pixel in points.

struct Globals {
    viewport: vec2<f32>,
    aa: f32,
    srgb_target: f32,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var atlas_tex: texture_2d<f32>;
@group(0) @binding(2) var atlas_smp: sampler;
@group(0) @binding(3) var image_tex: texture_2d<f32>;
@group(0) @binding(4) var image_smp: sampler;

struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) shape: vec4<f32>,   // rect: center.xy half.xy | line: a.xy b.xy | mask: uv.xy
    @location(2) radii: vec4<f32>,   // rect: tl tr br bl       | line: half_width
    @location(3) color: vec4<f32>,
    @location(4) color2: vec4<f32>,  // rect border colour
    @location(5) gradient_color: vec4<f32>,
    @location(6) effect: vec4<f32>,
    @location(7) extra: vec2<f32>,   // x: border width, y: mode
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec2<f32>,
    @location(1) shape: vec4<f32>,
    @location(2) radii: vec4<f32>,
    @location(3) color: vec4<f32>,
    @location(4) color2: vec4<f32>,
    @location(5) gradient_color: vec4<f32>,
    @location(6) effect: vec4<f32>,
    @location(7) extra: vec2<f32>,
};

@vertex
fn vs_main(v: VsIn) -> VsOut {
    var o: VsOut;
    let ndc = v.pos / globals.viewport * 2.0 - vec2<f32>(1.0, 1.0);
    o.clip = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    o.world = v.pos;
    o.shape = v.shape;
    o.radii = v.radii;
    o.color = v.color;
    o.color2 = v.color2;
    o.gradient_color = v.gradient_color;
    o.effect = v.effect;
    o.extra = v.extra;
    return o;
}

fn sd_round_box(p: vec2<f32>, half: vec2<f32>, radii: vec4<f32>) -> f32 {
    // radii = (top_left, top_right, bottom_right, bottom_left); y points down.
    var r: f32;
    if (p.x > 0.0) {
        r = select(radii.y, radii.z, p.y > 0.0);
    } else {
        r = select(radii.x, radii.w, p.y > 0.0);
    }
    r = clamp(r, 0.0, min(half.x, half.y));
    let q = abs(p) - half + vec2<f32>(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - r;
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

fn out_color(rgb: vec3<f32>, a: f32) -> vec4<f32> {
    var c = rgb;
    if (globals.srgb_target > 0.5) {
        c = to_linear(c);
    }
    // Premultiplied alpha output.
    return vec4<f32>(c * a, a);
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let mode = i32(i.extra.y + 0.5);
    let aa = globals.aa;
    if (mode == 8) {
        var t = select(i.shape.x, length(i.shape.xy), i.extra.x > 0.5);
        if (i.shape.z > 1.5) {
            t = 1.0 - abs((t - floor(t * 0.5) * 2.0) - 1.0);
        } else if (i.shape.z > 0.5) {
            t = fract(t);
        } else {
            t = clamp(t, 0.0, 1.0);
        }
        var c = i.effect;
        if (t < i.radii.x) {
            c = i.color;
        } else if (t < i.radii.y) {
            c = mix(i.color, i.color2, (t-i.radii.x)/(i.radii.y-i.radii.x));
        } else if (t < i.radii.z) {
            c = mix(i.color2, i.gradient_color, (t-i.radii.y)/(i.radii.z-i.radii.y));
        } else if (t < i.radii.w) {
            c = mix(i.gradient_color, i.effect, (t-i.radii.z)/(i.radii.w-i.radii.z));
        }
        return out_color(c.rgb,c.a);
    }
    if (mode == 7) {
        // Retained triangle mesh; the hardware rasterizer owns coverage.
        return out_color(i.color.rgb, i.color.a);
    }
    if (mode == 5) {
        // Distance-feathered analytical shadow: a single quad, no blur render targets.
        let d = sd_round_box(i.world - i.shape.xy, i.shape.zw, i.radii);
        let width = max(i.effect.x, aa);
        let p = clamp((width - d) / (2.0 * width), 0.0, 1.0);
        let coverage = p * p * (3.0 - 2.0 * p);
        return out_color(i.color.rgb, i.color.a * coverage);
    }
    if (mode == 6) {
        // Frosted glass: blurred frame copy under a rounded mask, then the tint.
        let d = sd_round_box(i.world - i.shape.xy, i.shape.zw, i.radii);
        let cov = clamp(0.5 - d / aa, 0.0, 1.0);
        let blurred = textureSample(image_tex, image_smp, i.world / globals.viewport).rgb;
        return out_color(mix(blurred, i.color.rgb, i.color.a), cov);
    }
    if (mode == 1) {
        let cov = textureSample(atlas_tex, atlas_smp, i.shape.xy).r;
        return out_color(i.color.rgb, i.color.a * cov);
    }
    if (mode == 3) {
        let sample_color = textureSample(image_tex, image_smp, i.shape.xy);
        return out_color(sample_color.rgb * i.color.rgb, sample_color.a * i.color.a);
    }
    if (mode == 2) {
        let a = i.shape.xy;
        let b = i.shape.zw;
        let pa = i.world - a;
        let ba = b - a;
        let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
        let d = length(pa - ba * h);
        let cov = clamp((i.radii.x - d) / aa + 0.5, 0.0, 1.0);
        return out_color(i.color.rgb, i.color.a * cov);
    }
    // Modes 0 and 4: a single rounded SDF shape; mode 4 adds a vertical
    // colour gradient and a restrained top-edge highlight.
    let d = sd_round_box(i.world - i.shape.xy, i.shape.zw, i.radii);
    let outer = clamp(0.5 - d / aa, 0.0, 1.0);
    let bw = i.extra.x;
    var fill_rgb = i.color.rgb;
    var fill_alpha = i.color.a;
    if (mode == 4) {
        let top = i.shape.y - i.shape.w;
        let t = clamp((i.world.y - top) / max(i.shape.w * 2.0, aa), 0.0, 1.0);
        fill_rgb = mix(i.color.rgb, i.gradient_color.rgb, t);
        fill_alpha = mix(i.color.a, i.gradient_color.a, t);
        let top_light = 1.0 - smoothstep(0.0, aa * 2.0, i.world.y - top);
        fill_rgb = mix(fill_rgb, vec3<f32>(1.0), top_light * clamp(i.effect.y, 0.0, 1.0) * 0.12);
    }
    let inner = select(outer, clamp(0.5 - (d + bw) / aa, 0.0, 1.0), bw > 0.0);
    let fill_a = fill_alpha * inner;
    let ring_a = i.color2.a * (outer - inner);
    var ring_rgb = i.color2.rgb;
    if (globals.srgb_target > 0.5) {
        fill_rgb = to_linear(fill_rgb);
        ring_rgb = to_linear(ring_rgb);
    }
    return vec4<f32>(fill_rgb * fill_a + ring_rgb * ring_a, fill_a + ring_a);
}

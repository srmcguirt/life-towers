// Painted light at the end of the day: a warm sun, violet shade with a soft edge, brush marks,
// and lilac haze in the distance. How strong all of that is comes from `drama`: full for key art,
// and less while playing, so that the map stays easy to read.
//
// The alpha channel of a corner says which surface it belongs to, before the decimal point, and in
// sixteenths after it what it is made of (`Mat::touch` in `kit.rs`), plus 8 for something drawn in
// detail. The alpha channel that comes out carries what `lines.wesl` needs: the surface, and after
// the point how far away it is.

import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_view_bindings as view_bindings,
    shadows::fetch_directional_shadow,
};

struct Paint {
    drama: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> paint: Paint;

// Metres at which the distance runs out. `lines.wesl` has the same figure.
const REACH: f32 = 1600.0;
// Metres within which things in detail have lines inside them, and the number for those without.
const DETAIL: f32 = 75.0;
const SMALL: f32 = 63.0;
// The number in between, for a few metres. No line is drawn from one to the next.
const ENDS: f32 = 62.0;

// What a surface is made of.
const BRICK: u32 = 1u;
const BOARDS: u32 = 2u;
const SHINGLE: u32 = 3u;
const GLASS: u32 = 4u;
const LEAVES: u32 = 5u;
const LIGHT: u32 = 6u;
const PAVING: u32 = 7u;

// The palette of this place, in linear light. Another city would have one of its own.
const SUN: vec3<f32> = vec3<f32>(1.75, 1.16, 0.70);
const SHADE: vec3<f32> = vec3<f32>(0.33, 0.25, 0.52);
// The same two with no drama at all: a clear afternoon.
const PLAIN_SUN: vec3<f32> = vec3<f32>(1.42, 1.30, 1.12);
const PLAIN_SHADE: vec3<f32> = vec3<f32>(0.36, 0.42, 0.60);
const BLUE: vec3<f32> = vec3<f32>(0.16, 0.42, 0.80);
const PEACH: vec3<f32> = vec3<f32>(1.0, 0.42, 0.20);
const ROSE: vec3<f32> = vec3<f32>(0.90, 0.22, 0.38);
const LILAC: vec3<f32> = vec3<f32>(0.42, 0.22, 0.62);
const DUSK: vec3<f32> = vec3<f32>(0.13, 0.10, 0.40);

fn hash(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let x = vec2<f32>(0.0, 1.0);
    return mix(
        mix(mix(hash(i), hash(i + x.yxx), u.x), mix(hash(i + x.xyx), hash(i + x.yyx), u.x), u.y),
        mix(mix(hash(i + x.xxy), hash(i + x.yxy), u.x), mix(hash(i + x.xyy), hash(i + x.yyy), u.x), u.y),
        u.z);
}

fn clouds(p: vec3<f32>) -> f32 {
    return 0.5 * noise(p) + 0.25 * noise(p * 2.1) + 0.125 * noise(p * 4.3) + 0.0625 * noise(p * 8.7);
}

// The sky one way: peach by the sun, then rose, lilac and dusk.
fn sky(way: vec3<f32>, sun: vec3<f32>) -> vec3<f32> {
    let level = normalize(vec3<f32>(sun.x, 0.10, sun.z));
    let calm = 1.0 - paint.drama;
    let near = 0.5 + 0.5 * dot(way, level);
    let up = max(way.y, 0.0);
    var c = mix(mix(LILAC, ROSE, smoothstep(0.35, 0.9, near)), PEACH, smoothstep(0.72, 1.0, near));
    c = mix(c, mix(LILAC, ROSE, 0.45 * near), smoothstep(0.02, 0.28, up));
    c = mix(c, DUSK, smoothstep(0.22, 0.85, up));
    return mix(c, BLUE, calm * (0.45 + 0.5 * smoothstep(0.0, 0.4, up)));
}

// The marks a painter would put on a surface to say what it is made of: some of the bricks, not all.
// They go away where they would be finer than the brush. `pixel` is how much of the world one covers.
fn marks(stuff: u32, place: vec3<f32>, n: vec3<f32>, pixel: f32) -> f32 {
    let along = normalize(vec3<f32>(n.z, 0.0, -n.x) + vec3<f32>(1e-5, 0.0, 0.0));
    let u = dot(place, along);
    // The way up a wall or a roof.
    let v = place.y / max(sqrt(1.0 - n.y * n.y), 0.05);
    if (stuff == BRICK) {
        let row = floor(v / 0.24);
        let x = u / 0.66 + 0.5 * (row - 2.0 * floor(row / 2.0));
        let inside = step(0.05, fract(x)) * step(fract(x), 0.95) * step(0.12, fract(v / 0.24));
        let one = hash(vec3<f32>(floor(x), row, 3.0));
        let some = smoothstep(0.38, 0.62, noise(place * 0.55));
        return inside * (0.20 * step(one, 0.10) - 0.24 * step(0.80, one)) * some * smoothstep(1.2, 3.5, 0.24 / pixel);
    }
    if (stuff == BOARDS && abs(n.y) < 0.5) {
        return -0.20 * step(fract(v / 0.30), 0.16) * smoothstep(2.5, 7.0, 0.30 / pixel);
    }
    if (stuff == SHINGLE && n.y < 0.985) {
        let row = floor(v / 0.50);
        let one = hash(vec3<f32>(floor(u / 0.85 + 0.5 * (row - 2.0 * floor(row / 2.0))), row, 5.0));
        let edge = step(fract(v / 0.50), 0.14);
        return ((one - 0.5) * 0.20 - 0.16 * edge) * smoothstep(2.0, 6.0, 0.50 / pixel);
    }
    if (stuff == PAVING) {
        let slab = place.xz / 1.4;
        let one = hash(vec3<f32>(floor(slab), 9.0));
        let gap = 1.0 - step(0.05, fract(slab.x)) * step(0.05, fract(slab.y));
        return ((one - 0.5) * 0.10 - 0.13 * gap) * smoothstep(8.0, 22.0, 1.4 / pixel);
    }
    return 0.0;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let view = view_bindings::view;
    let place = in.world_position.xyz;
    let far = distance(view.world_position, place);
    let look = (place - view.world_position) / far;
    let sun = view_bindings::lights.directional_lights[0].direction_to_light;
    let code = u32(floor(fract(in.color.a) * 16.0));
    let stuff = code & 7u;
    var number = floor(in.color.a);
    if (code >= 8u && far > DETAIL) {
        number = select(SMALL, ENDS, far < DETAIL + 4.0);
    }
    let away = 0.9 * clamp(far / REACH, 0.0, 1.0);

    if (number == 7.0) {
        // The sky, with a low sun and long streaks of cloud.
        let level = normalize(vec3<f32>(sun.x, 0.10, sun.z));
        var c = sky(look, sun);
        let streak = clouds(vec3<f32>(look.x * 3.0, look.y * 16.0, look.z * 3.0) + 7.0);
        let bright = mix(ROSE, PEACH * 1.2, smoothstep(0.0, 0.9, dot(look, level)));
        c = mix(c, bright, 0.75 * smoothstep(0.46, 0.62, streak) * smoothstep(0.0, 0.06, look.y));
        let disc = dot(look, level);
        c += vec3<f32>(1.0, 0.55, 0.22) * (pow(max(disc, 0.0), 60.0) * 0.6 + smoothstep(0.9991, 0.9994, disc) * 2.0);
        return vec4<f32>(c, 7.9);
    }

    var n = normalize(in.world_normal);
    let leaves = stuff == LEAVES;
    let glow = stuff == LIGHT;
    let pixel = far * 2.0 / (view.clip_from_view[1][1] * view.viewport.w);
    var c = in.color.rgb;

    // Leaves: a ragged edge, and dabs of light and dark.
    if (leaves) {
        let grain = mix(2.6, 0.9, smoothstep(60.0, 700.0, far));
        let dab = noise(place * grain);
        if (-dot(n, look) < 0.62 * dab - 0.10) {
            discard;
        }
        let turn = vec3<f32>(noise(place * grain + 11.0), noise(place * grain + 23.0), noise(place * grain + 37.0)) - 0.5;
        n = normalize(n + turn * 0.9);
        c *= 0.80 + 0.40 * dab;
    }

    // Four looks at the shadow around this spot, for a soft edge.
    let side = normalize(cross(normalize(in.world_normal), sun + vec3<f32>(0.01, 0.02, 0.0)));
    let other = cross(normalize(in.world_normal), side);
    let wide = clamp(far * 0.0012, 0.12, 1.2);
    let view_z = dot(vec4<f32>(
        view.view_from_world[0].z,
        view.view_from_world[1].z,
        view.view_from_world[2].z,
        view.view_from_world[3].z,
    ), in.world_position);
    var open = 0.0;
    for (var k = 0; k < 4; k++) {
        let s = f32(k & 1) * 2.0 - 1.0;
        let t = f32(k >> 1) * 2.0 - 1.0;
        let spot = in.world_position + vec4<f32>((side * s + other * t) * wide, 0.0);
        open += 0.25 * fetch_directional_shadow(0u, spot, normalize(in.world_normal), view_z, in.position.xy);
    }
    let facing = dot(n, sun);
    // Two tones, with a gradient inside the lit one.
    let lit = open * smoothstep(-0.02, 0.22, facing) * (0.74 + 0.36 * clamp(facing, 0.0, 1.0));

    // Brush marks: long strokes along the ground, and broad patches.
    let stroke = noise(vec3<f32>(place.x * 0.9 + place.z * 0.5, place.y * 1.3, place.z * 0.25 - place.x * 0.12) * 1.4);
    let patch_ = noise(place * 0.045);
    let calm = smoothstep(900.0, 200.0, far);
    c *= 1.0 + (stroke - 0.5) * 0.22 * calm + (patch_ - 0.5) * 0.34;
    c *= 1.0 + marks(stuff, place, n, pixel);
    if (number == 1.0 || number == 2.0) {
        // Grass goes dry in places.
        c = mix(c, c * vec3<f32>(1.5, 0.98, 0.70), 0.7 * smoothstep(0.45, 0.8, patch_));
    }

    // The sky fills the shade, more from above.
    let warm = mix(PLAIN_SUN, SUN, paint.drama);
    let fill = mix(PLAIN_SHADE, SHADE, paint.drama) * (0.85 + 0.35 * n.y);
    var out = c * mix(fill, warm, clamp(lit, 0.0, 1.0));

    if (number == 3.0) {
        // Water holds the sky, broken up by ripples.
        let ripple = noise(vec3<f32>(place.x * 0.13 + place.z * 0.05, 0.0, place.z * 1.0)) - 0.5;
        let wave = noise(vec3<f32>(place.x * 0.06 + 9.0, 0.0, place.z * 0.10)) - 0.5;
        let m = normalize(vec3<f32>(ripple * 0.12, 1.0, wave * 0.18));
        let back = reflect(look, m);
        let bend = 0.10 + mix(0.45, 0.85, paint.drama) * pow(1.0 - clamp(-dot(look, m), 0.0, 1.0), 2.0);
        let held = sky(normalize(vec3<f32>(back.x, abs(back.y), back.z)), sun);
        out = mix(c * mix(fill * 1.6, warm * 0.6, open), held, bend);
        out += PEACH * smoothstep(0.17, 0.30, ripple) * 0.35 * paint.drama * open;
    } else if (glow) {
        // Uneven, as if somebody is in there.
        out = c * (0.80 + 0.55 * noise(place * vec3<f32>(1.3, 0.9, 1.3)));
    } else if (stuff == GLASS && abs(n.y) < 0.8) {
        // Panes hold a bit of the sky, in slanted strokes.
        let back = reflect(look, n);
        let held = sky(normalize(vec3<f32>(back.x, abs(back.y) + 0.08, back.z)), sun);
        let slant = fract((place.x + place.z) * 0.42 + place.y * 0.55);
        let stroke_ = smoothstep(0.10, 0.16, slant) * smoothstep(0.42, 0.36, slant) + smoothstep(0.50, 0.55, slant) * smoothstep(0.66, 0.61, slant);
        let glint = 0.16 + 0.34 * stroke_ * smoothstep(2.0, 6.0, 0.5 / pixel) + 0.35 * pow(1.0 - clamp(-dot(look, n), 0.0, 1.0), 3.0);
        out = mix(out, held, glint);
    } else {
        // A warm rim where the sun comes from behind.
        let rim = pow(1.0 - clamp(-dot(n, look), 0.0, 1.0), 3.0) * clamp(dot(look, sun) + 0.35, 0.0, 1.0);
        out += PEACH * rim * open * 0.8 * paint.drama * step(8.0, number);
    }

    // Haze, warmer toward the sun.
    let haze = 1.0 - exp(-max(far - mix(700.0, 150.0, paint.drama), 0.0) / mix(2600.0, 900.0, paint.drama));
    out = mix(out, sky(normalize(vec3<f32>(look.x, 0.02, look.z)), sun) * 0.92, haze * 0.85);
    // Soften the brightest colors instead of cutting them off.
    out = mix(out, 1.0 - exp(-out * 1.35), smoothstep(vec3<f32>(0.45), vec3<f32>(1.0), out));
    return vec4<f32>(out, number + away);
}

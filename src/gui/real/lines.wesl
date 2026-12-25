// The finish on the picture: small flat dabs, as from a brush, and thin dark lines on top along
// the edges between surfaces. `ink.wesl` says what the alpha channel holds.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

const REACH: f32 = 1600.0;
// Dark plum, which sits better in warm light than black does.
const INK: vec3<f32> = vec3<f32>(0.022, 0.008, 0.030);

struct Lines {
    /// Width of the nearest lines, in pixels of a window 900 high.
    wide: f32,
    /// How much stronger the colors get: 0 on the map, 1 for key art.
    vivid: f32,
}

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var picture_sampler: sampler;
@group(0) @binding(2) var<uniform> lines: Lines;

// Of the four squares that touch this spot, the one with the most even color. This keeps edges
// sharp and flattens everything between them.
fn dab(here: vec2<i32>, size: vec2<i32>, step_: i32) -> vec3<f32> {
    var best = vec3<f32>(0.0);
    var least = 1e9;
    for (var q = 0; q < 4; q++) {
        let way = vec2<i32>((q & 1) * 2 - 1, (q >> 1) * 2 - 1);
        var sum = vec3<f32>(0.0);
        var squares = vec3<f32>(0.0);
        for (var y = 0; y < 3; y++) {
            for (var x = 0; x < 3; x++) {
                let spot = clamp(here + vec2<i32>(x, y) * way * step_, vec2<i32>(0), size - 1);
                let c = textureLoad(picture, spot, 0).rgb;
                sum += c;
                squares += c * c;
            }
        }
        let mean = sum / 9.0;
        let uneven = dot(squares / 9.0 - mean * mean, vec3<f32>(1.0));
        if (uneven < least) {
            least = uneven;
            best = mean;
        }
    }
    return best;
}

// Deeper and brighter color, for menus and key art.
fn vivid(c: vec3<f32>) -> vec3<f32> {
    let grey = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    let deep = clamp(mix(vec3<f32>(grey), c, 1.12), vec3<f32>(0.0), vec3<f32>(1.0));
    return min(pow(deep, vec3<f32>(1.2)) * 1.4, vec3<f32>(1.0));
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(picture));
    let here = vec2<i32>(in.position.xy);
    let middle = textureLoad(picture, here, 0);
    let away = fract(middle.a) / 0.9 * REACH;
    let scale = f32(size.y) / 900.0;
    let plain = dab(here, size, max(i32(round(scale * 0.75)), 1));
    let color = mix(plain, vivid(plain), lines.vivid);

    let reach = max(i32(round(scale * lines.wide * mix(1.0, 0.5, smoothstep(60.0, 350.0, away)))), 1);
    var edge = 0.0;
    var nearest = away;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let spot = clamp(here + vec2<i32>(x, y) * reach, vec2<i32>(0), size - 1);
            let there = textureLoad(picture, spot, 0).a;
            // Only one side of an edge is inked, the one with the lower number. The ground has the
            // lowest numbers and small things the highest, so those keep all of their color.
            // Where a detailed thing goes from many lines to none, the change itself is no edge.
            let fades = (floor(there) == 62.0 && middle.a >= 35.0) || (floor(there) == 63.0 && floor(middle.a) == 62.0);
            if (floor(there) > floor(middle.a) && !fades) {
                edge += 1.0;
                nearest = min(nearest, fract(there) / 0.9 * REACH);
            }
        }
    }
    // Far away the lines go altogether.
    let strength = clamp(edge / 3.0, 0.0, 1.0) * mix(0.90, 0.0, smoothstep(250.0, 1300.0, nearest));
    return vec4<f32>(mix(color, INK, strength), 1.0);
}

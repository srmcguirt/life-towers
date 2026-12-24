// Ink along every edge between two surfaces: thick up close, thin and pale far away. `ink.wesl`
// says what the alpha channel holds.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

const REACH: f32 = 1600.0;
const INK: vec3<f32> = vec3<f32>(0.006, 0.006, 0.010);

struct Lines {
    /// Width of the nearest lines, in pixels of a window 900 high.
    wide: f32,
}

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var picture_sampler: sampler;
@group(0) @binding(2) var<uniform> lines: Lines;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(picture));
    let here = vec2<i32>(in.position.xy);
    let middle = textureLoad(picture, here, 0);
    let away = fract(middle.a) / 0.9 * REACH;

    let scale = f32(size.y) / 900.0 * lines.wide;
    let reach = max(i32(round(scale * mix(1.0, 0.5, smoothstep(120.0, 700.0, away)))), 1);
    var edge = 0.0;
    var nearest = away;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let spot = clamp(here + vec2<i32>(x, y) * reach, vec2<i32>(0), size - 1);
            let there = textureLoad(picture, spot, 0).a;
            // Only one side of an edge is inked, the one with the lower number. The ground has the
            // lowest numbers and small things the highest, so those keep all of their color.
            if (floor(there) > floor(middle.a)) {
                edge += 1.0;
                nearest = min(nearest, fract(there) / 0.9 * REACH);
            }
        }
    }
    // Far away there are more edges than room for ink.
    let strength = clamp(edge / 2.0, 0.0, 1.0) * mix(1.0, 0.25, smoothstep(300.0, 1300.0, nearest));
    return vec4<f32>(mix(middle.rgb, INK, strength), 1.0);
}

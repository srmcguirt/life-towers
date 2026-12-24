// Flat color, with sun or shade and nothing in between. The edge of a shadow breaks up into dots,
// as in a printed comic. The alpha channel carries what `lines.wesl` needs to draw the ink: which
// surface this is, before the decimal point, and how far away it is, after it.

import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_view_bindings as view_bindings,
    shadows::fetch_directional_shadow,
};

// Metres at which the distance runs out. `lines.wesl` has the same figure.
const REACH: f32 = 1600.0;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let view = view_bindings::view;
    let far = distance(view.world_position, in.world_position.xyz);
    let view_z = dot(vec4<f32>(
        view.view_from_world[0].z,
        view.view_from_world[1].z,
        view.view_from_world[2].z,
        view.view_from_world[3].z,
    ), in.world_position);
    let n = normalize(in.world_normal);
    let sun = view_bindings::lights.directional_lights[0].direction_to_light;

    // Four looks at the shadow around this spot, so that its edge is wide enough for the dots.
    let a = normalize(cross(n, sun + vec3<f32>(0.01, 0.02, 0.0)));
    let b = cross(n, a);
    let wide = clamp(far * 0.003, 0.25, 2.5);
    var light = 0.0;
    for (var k = 0; k < 4; k++) {
        let s = f32(k & 1) * 2.0 - 1.0;
        let t = f32(k >> 1) * 2.0 - 1.0;
        let spot = in.world_position + vec4<f32>((a * s + b * t) * wide, 0.0);
        light += 0.25 * fetch_directional_shadow(0u, spot, n, view_z, in.position.xy);
    }
    light = min(light, smoothstep(-0.05, 0.35, dot(n, sun)));

    // A grid of dots at 45 degrees. They grow as the light goes, until they meet.
    let cell = max(view.viewport.w / 180.0, 4.0);
    let grid = vec2<f32>(in.position.x + in.position.y, in.position.x - in.position.y) * 0.7071 / cell;
    let from_dot = length(fract(grid) - 0.5) * 1.35;
    let lit = smoothstep(-0.12, 0.12, light * 1.3 - 0.16 - (1.0 - from_dot));

    let shade = in.color.rgb * vec3<f32>(0.22, 0.27, 0.45);
    let away = 0.9 * clamp(far / REACH, 0.0, 1.0);
    return vec4<f32>(mix(shade, in.color.rgb, lit), round(in.color.a) + away);
}

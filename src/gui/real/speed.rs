//! How fast this computer draws the map, for `--measure`. Nothing here runs in a normal game.

use std::collections::BTreeMap;

use bevy::diagnostic::DiagnosticsStore;
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::renderer::RenderAdapterInfo;

/// Frames to let pass first, while shapes and shaders load.
const WARM: usize = 240;
const COUNT: usize = 900;

#[derive(Resource, Default)]
struct Speed {
    seen: usize,
    /// Milliseconds between frames.
    frames: Vec<f64>,
    /// Milliseconds of work on the graphics card, by step.
    steps: BTreeMap<String, Vec<f64>>,
}

pub fn add(app: &mut App) {
    app.add_plugins(RenderDiagnosticsPlugin).init_resource::<Speed>().add_systems(Last, watch);
}

fn middle(v: &mut [f64], share: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(((v.len() as f64 - 1.0) * share) as usize).copied().unwrap_or(0.0)
}

fn watch(time: Res<Time<Real>>, store: Res<DiagnosticsStore>, card: Res<RenderAdapterInfo>, shapes: Query<&Mesh3d>, mut speed: ResMut<Speed>, mut exit: MessageWriter<AppExit>) {
    speed.seen += 1;
    if speed.seen <= WARM {
        return;
    }
    speed.frames.push(1000.0 * time.delta_secs_f64());
    for d in store.iter().filter(|d| d.path().as_str().ends_with("elapsed_gpu")) {
        if let Some(v) = d.value() {
            speed.steps.entry(d.path().as_str().to_owned()).or_default().push(v);
        }
    }
    if speed.frames.len() < COUNT {
        return;
    }
    let speed = &mut *speed;
    println!("{} ({:?}), {} shapes", card.name, card.backend, shapes.iter().len());
    println!("frame    half of them under {:.2} ms, 99 in 100 under {:.2} ms", middle(&mut speed.frames, 0.5), middle(&mut speed.frames, 0.99));
    let mut all = 0.0;
    for (name, times) in &mut speed.steps {
        let usual = middle(times, 0.5);
        all += usual;
        if usual > 0.02 {
            println!("card     {usual:6.2} ms  {}", name.trim_start_matches("render/").trim_end_matches("/elapsed_gpu"));
        }
    }
    println!("card     {all:6.2} ms  together");
    exit.write(AppExit::Success);
}

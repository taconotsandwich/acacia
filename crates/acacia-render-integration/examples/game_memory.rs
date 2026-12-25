//! What a game holds in memory once it runs, and what each of its frames
//! allocates. Each case builds a player on the player's own plugin assembly
//! in a process of its own, as a game has, runs its first frames, and then
//! counts what the next ones ask of the allocator. A frame in which nothing
//! happens needs no memory, so what the still worlds allocate is waste.
//!
//! `headless` runs players without a graphics device, which any host can;
//! `drawn` runs players that draw offscreen. What a graphics driver allocates
//! is its own and is not counted. The player is built without parallel
//! systems, whose scheduling allocates as the threads happen to meet.

use std::env;
use std::path::Path;
use std::process::Command;

use acacia_app::{App, Time};
use acacia_benchmark_support::counting_alloc::{Heap, ProcessCountingAllocator};
use acacia_benchmark_support::{record_context, record_measurement, set_case};
use acacia_gpu::GpuDevice;
use acacia_gpu::test_helpers::GpuFacts;
use acacia_render::FrameTarget;
use acacia_runtime::{PlayerGraphics, PlayerOutput};

#[path = "game_frame/player.rs"]
mod player;
#[path = "game_frame/worlds.rs"]
mod worlds;

use player::{PACKAGES_2D, PACKAGES_3D, PACKAGES_ANIMATED_3D};

#[global_allocator]
static ALLOCATOR: ProcessCountingAllocator = ProcessCountingAllocator;

/// The frames in which a game creates what it keeps.
const FIRST_FRAMES: u64 = 120;
const MEASURED_FRAMES: u64 = 240;

/// The packages of a 2D game that uses most of the engine. Audio opens the
/// host's sound output, so the bytes held compare between runs of one host.
const PACKAGES_MANY_2D: &[&str] = &[
    "acacia-core",
    "acacia-input",
    "acacia-window",
    "acacia-rendering",
    "acacia-rendering2d",
    "acacia-animation2d",
    "acacia-audio",
    "acacia-lighting2d",
    "acacia-navigation",
    "acacia-navigation2d",
    "acacia-particles2d",
    "acacia-physics",
    "acacia-physics2d",
    "acacia-tilemap",
    "acacia-tweening",
    "acacia-ui",
];
/// The packages of a 3D game that uses most of the engine.
const PACKAGES_MANY_3D: &[&str] = &[
    "acacia-core",
    "acacia-input",
    "acacia-window",
    "acacia-rendering",
    "acacia-post",
    "acacia-rendering3d",
    "acacia-animation3d",
    "acacia-audio",
    "acacia-environment3d",
    "acacia-navigation",
    "acacia-navigation3d",
    "acacia-particles3d",
    "acacia-physics",
    "acacia-physics3d",
    "acacia-tweening",
    "acacia-ui",
];

struct Case {
    id: &'static str,
    packages: &'static [&'static str],
    populate: Populate,
    /// Whether the world holds anything the camera draws.
    populated: bool,
}

enum Populate {
    World(fn(&mut App)),
    /// A world whose objects need textures on the device.
    WorldOnGpu(fn(&mut App, &GpuDevice)),
}

fn meshes_at_rest(app: &mut App) {
    worlds::meshes_at_rest(app);
}

const HEADLESS: [Case; 6] = [
    Case {
        id: "game.memory.2d.empty",
        packages: PACKAGES_2D,
        populate: Populate::World(worlds::empty_2d),
        populated: false,
    },
    Case {
        id: "game.memory.2d.many-packages",
        packages: PACKAGES_MANY_2D,
        populate: Populate::World(worlds::empty_2d),
        populated: false,
    },
    Case {
        id: "game.memory.3d.empty",
        packages: PACKAGES_3D,
        populate: Populate::World(worlds::empty_3d),
        populated: false,
    },
    Case {
        id: "game.memory.3d.meshes-1000",
        packages: PACKAGES_3D,
        populate: Populate::World(worlds::meshes),
        populated: true,
    },
    Case {
        id: "game.memory.3d.meshes-at-rest-1000",
        packages: PACKAGES_ANIMATED_3D,
        populate: Populate::World(meshes_at_rest),
        populated: true,
    },
    Case {
        id: "game.memory.3d.many-packages.meshes-at-rest-1000",
        packages: PACKAGES_MANY_3D,
        populate: Populate::World(meshes_at_rest),
        populated: true,
    },
];

const DRAWN: [Case; 5] = [
    Case {
        id: "game.memory-drawn.2d.empty",
        packages: PACKAGES_2D,
        populate: Populate::World(worlds::empty_2d),
        populated: false,
    },
    Case {
        id: "game.memory-drawn.2d.sprites-1000",
        packages: PACKAGES_2D,
        populate: Populate::WorldOnGpu(worlds::sprites),
        populated: true,
    },
    Case {
        id: "game.memory-drawn.3d.empty",
        packages: PACKAGES_3D,
        populate: Populate::World(worlds::empty_3d),
        populated: false,
    },
    Case {
        id: "game.memory-drawn.3d.meshes-1000",
        packages: PACKAGES_3D,
        populate: Populate::World(worlds::meshes),
        populated: true,
    },
    Case {
        id: "game.memory-drawn.3d.meshes-at-rest-1000",
        packages: PACKAGES_ANIMATED_3D,
        populate: Populate::World(meshes_at_rest),
        populated: true,
    },
];

fn main() {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments.as_slice() {
        ["prepare", _, destination, "drawn"] => {
            // A renderer builds its pipelines for every package compiled into
            // the program, and draws nothing when one of their shaders is
            // missing. So the library holds the shaders of all of them,
            // whichever a case turns on.
            let packages = [PACKAGES_MANY_2D, PACKAGES_MANY_3D].concat();
            player::bake_shaders(packages, Path::new(destination));
        }
        ["headless"] => {
            for case in &HEADLESS {
                run_alone(&["headless", case.id]);
            }
        }
        ["headless", id] => headless(find(&HEADLESS, id)),
        ["run", directory, "drawn"] => {
            for case in &DRAWN {
                run_alone(&["run", directory, "drawn", case.id]);
            }
        }
        ["run", directory, "drawn", id] => drawn(find(&DRAWN, id), Path::new(directory)),
        _ => panic!("usage: game_memory headless [CASE] | prepare ROOT DEST drawn | run DEST drawn [CASE]"),
    }
}

/// Run this program again for one case, so no case holds what another left.
fn run_alone(arguments: &[&str]) {
    let program = env::current_exe().expect("the benchmark's own path");
    let status = Command::new(program)
        .args(arguments)
        .status()
        .expect("start the case's process");
    assert!(status.success(), "{arguments:?} ended with {status}");
}

fn find<'a>(cases: &'a [Case], id: &str) -> &'a Case {
    cases
        .iter()
        .find(|case| case.id == id)
        .unwrap_or_else(|| panic!("no case is named {id}"))
}

fn headless(case: &Case) {
    let mut app = player::assemble(case.id, case.packages, PlayerOutput::Headless, PlayerGraphics::Open);
    match case.populate {
        Populate::World(populate) => populate(&mut app),
        Populate::WorldOnGpu(_) => panic!("{}: a headless player has no graphics device", case.id),
    }
    measure(case, app, |_| {});
}

fn drawn(case: &Case, directory: &Path) {
    let shaders = player::baked_shaders(directory);
    let gpu = player::open_gpu();
    record_context("gpu-adapter", &GpuFacts::from_device(&gpu).evidence_line());
    let mut app = player::offscreen(case.id, case.packages, &gpu, &shaders);
    match case.populate {
        Populate::World(populate) => populate(&mut app),
        Populate::WorldOnGpu(populate) => populate(&mut app, &gpu),
    }
    let app = measure(case, app, |app| {
        gpu.poll_wait().expect("the frame's GPU work completes");
        app.world
            .resource::<FrameTarget>()
            .render_result()
            .unwrap_or_else(|error| panic!("{}: the frame did not render: {error}", case.id));
    });
    player::assert_drawn(case.id, case.populated, &gpu, &app);
}

/// Run the first frames of `app`, then count what each later one allocates.
/// `end_frame` runs after every frame.
fn measure(case: &Case, mut app: App, mut end_frame: impl FnMut(&App)) -> App {
    let clock = player::step_evenly(&mut app);
    let mut frame = |app: &mut App| {
        clock.advance(app);
        app.update();
        end_frame(app);
    };
    for _ in 0..FIRST_FRAMES {
        frame(&mut app);
    }
    let before = Heap::now();
    for _ in 0..MEASURED_FRAMES {
        frame(&mut app);
    }
    let after = Heap::now();
    assert_eq!(
        app.world.resource::<Time>().frame_count(),
        FIRST_FRAMES + MEASURED_FRAMES,
        "{}: every frame ran",
        case.id
    );

    // Rust's table of the threads that run takes a block more or less with the
    // order they start in, so the blocks held are told, not compared.
    println!("{}: {} blocks held", case.id, before.held());
    let each_frame = |total: u64| total as f64 / MEASURED_FRAMES as f64;
    set_case(case.id);
    record_measurement("bytes", before.held_bytes() as f64);
    record(
        case,
        "frame-allocations",
        "count",
        each_frame(after.allocations - before.allocations),
    );
    record(
        case,
        "frame-bytes",
        "bytes",
        each_frame(after.allocated_bytes - before.allocated_bytes),
    );
    record(
        case,
        "growth",
        "bytes",
        after.held_bytes().saturating_sub(before.held_bytes()) as f64,
    );
    app
}

fn record(case: &Case, suffix: &str, metric: &str, value: f64) {
    set_case(&format!("{}.{suffix}", case.id));
    record_measurement(metric, value);
}

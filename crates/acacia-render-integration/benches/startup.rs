//! Instruction counts for a player starting: from a process that has built
//! nothing to an app that can run its first frame, and that first frame, in
//! which the schedule is built.
//!
//! The player starts without a window, so it opens no graphics device and
//! builds no pipelines. The prepare step packs the games. Each case has a
//! process to itself and starts one player in it, so what the engine sets up
//! once a process is in the count.
//!
//! The startup worlds name no asset. A boot looks at the assets its world waits
//! for every millisecond, so a count of that wait would follow the clock.

use std::path::Path;

use acacia_app::App;
use acacia_benchmark_support::{Instructions, criterion_parameterized_cases};
use acacia_binary::{Table, Value};
use acacia_node::{LoadedNodeRegistry, NodeFile};
use criterion::Criterion;

#[path = "support/counted.rs"]
mod counted;
#[path = "support/level.rs"]
mod level;
#[path = "support/packed_game.rs"]
mod packed_game;

use counted::{count, frame};
use level::{level, shared_assets};
use packed_game::{GAME_3D, PackedGame};

/// What a player is started on.
#[derive(Clone, Copy)]
struct Project {
    /// Its directory in the prepared fixture.
    name: &'static str,
    packages: &'static [&'static str],
    /// The nodes of the startup world, or none without one.
    nodes: Option<usize>,
}

const EMPTY: Project = Project {
    name: "empty",
    packages: &[],
    nodes: None,
};
const EMPTY_3D: Project = Project {
    name: "empty-3d",
    packages: GAME_3D,
    nodes: None,
};
const SMALL_3D: Project = Project {
    name: "small-3d",
    packages: GAME_3D,
    nodes: Some(100),
};
const LARGE_3D: Project = Project {
    name: "large-3d",
    packages: GAME_3D,
    nodes: Some(5_000),
};

impl Project {
    fn world(self) -> Option<NodeFile> {
        let mut world = level(1, self.nodes?);
        for node in &mut world.nodes {
            for fields in node.components.values_mut() {
                *fields = Value::Table(Table::new());
            }
        }
        Some(world)
    }

    fn pack(self, fixture: &Path) {
        let data = fixture.join(self.name);
        std::fs::create_dir_all(&data).expect("a data directory");
        PackedGame::pack(data, self.packages, &shared_assets(), self.world().as_ref());
    }

    fn open(self, fixture: &Path) -> PackedGame {
        PackedGame {
            data: fixture.join(self.name),
        }
    }

    fn assert_started(self, app: &App) {
        let registry = app.world.resource::<LoadedNodeRegistry>();
        match self.world() {
            Some(world) => assert!(registry.is_loaded(world.header.id)),
            None => assert!(registry.loaded_nodes().is_empty()),
        }
    }
}

fn suite(c: &mut Criterion<Instructions>) {
    if std::env::var_os("ACACIA_BENCH_RUN").is_none() {
        return;
    }
    let fixture = std::env::var_os("ACACIA_BENCH_FIXTURE").expect("the games must be prepared");
    let fixture = Path::new(&fixture);
    let mut group = c.benchmark_group("startup");
    criterion_parameterized_cases!(
        group,
        [
            ("startup.boot.empty", EMPTY),
            ("startup.boot.3d", EMPTY_3D),
            ("startup.boot.3d.100-nodes", SMALL_3D),
            ("startup.boot.3d.5000-nodes", LARGE_3D),
        ],
        |b, &project| {
            let game = project.open(fixture);
            count(b, || (), |()| game.boot(), |(), app| project.assert_started(app));
        }
    );
    criterion_parameterized_cases!(
        group,
        [
            ("startup.first-frame.3d", EMPTY_3D),
            ("startup.first-frame.3d.5000-nodes", LARGE_3D),
        ],
        |b, &project| {
            let game = project.open(fixture);
            count(b, || game.boot(), frame, |app, ()| project.assert_started(app));
        }
    );
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, suite);

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if let [action, _root, destination] = args.as_slice()
        && action == "prepare"
    {
        for project in [EMPTY, EMPTY_3D, SMALL_3D, LARGE_3D] {
            project.pack(Path::new(destination));
        }
        return;
    }
    counted::use_one_worker();
    benches();
}

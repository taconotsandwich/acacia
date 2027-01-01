//! Mirrors PrimeTween's published benchmark workloads
//! (`Benchmarks/Assets/DOTween_PrimeTweenTests.cs`): one shared target, linear
//! easing, and tight loops of one-line starts. The distinct variants add what a
//! shared target hides, the cost of reaching one entity per tween.
#![cfg(feature = "dimension-3d")]
use acacia_benchmark_support::{ThreadCountingAllocator, counting_alloc::measure_memory_operations};
use acacia_core::{Entity, Quaternion, Vector3};
use acacia_ecs::{World, transform3d::Transform3D};
use acacia_tween::engine::WorldTween;
use acacia_tween::*;
use std::{hint::black_box, time::Instant};

#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

const FRAME: f64 = 1.0 / 60.0;
const END: Vector3 = Vector3::new(0., 0., 10.);
const LONG: f64 = 100.;
const SHORT: f64 = 0.0001;
const WARM_TICKS: usize = 10;
const TICKS: usize = 64;
const ITERATIONS: usize = 100_000;
const SEQUENCES: usize = ITERATIONS / 4 - 1;

fn world(count: usize, shared: bool) -> (World, Vec<Entity>) {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    TweenPlugin::initialize(&mut world, count as u32 + 1).unwrap();
    let spawn = |world: &mut World| {
        let entity = world.spawn();
        world.add_component(entity, Transform3D::default());
        entity
    };
    let targets = if shared {
        vec![spawn(&mut world); count]
    } else {
        (0..count).map(|_| spawn(&mut world)).collect()
    };
    (world, targets)
}

fn coexisting() -> TweenSettings {
    TweenSettings {
        conflict: TweenConflictPolicy::Coexist,
        ..Default::default()
    }
}

fn position(target: Entity, duration: f64) -> TweenClip {
    TweenClip::to(
        TweenTarget::local_position_3d(target).unwrap(),
        END,
        duration,
        coexisting(),
    )
    .unwrap()
}

fn rotation(target: Entity, duration: f64) -> TweenClip {
    TweenClip::to(
        TweenTarget::local_rotation_3d(target).unwrap(),
        Quaternion::create_from_axis_angle(Vector3::UNIT_Z, 10f32.to_radians()),
        duration,
        coexisting(),
    )
    .unwrap()
}

fn with_curve(target: Entity, curve: &Curve<f32>) -> TweenClip {
    TweenClip::to(
        TweenTarget::local_position_3d(target).unwrap(),
        END,
        LONG,
        TweenSettings {
            curve: Some(curve.clone()),
            ..coexisting()
        },
    )
    .unwrap()
}

fn all_params(world: &mut World, target: Entity) -> TweenHandle {
    WorldTween::from_to(
        world,
        TweenTarget::local_position_3d(target).unwrap(),
        Vector3::ZERO,
        Vector3::ONE,
        SHORT,
        TweenSettings {
            ease: Ease::InOutBounce,
            repeat: TweenRepeat::yoyo(1).unwrap(),
            delay: SHORT,
            clock: TweenClock::REAL,
            ..coexisting()
        },
    )
    .unwrap()
}

fn custom(world: &mut World) -> TweenHandle {
    acacia_tween::engine::clip_play(
        &TweenClip::to(
            acacia_tween::engine::target_output(0f32, |_, value| {
                black_box(value);
            })
            .unwrap(),
            1f32,
            LONG,
            coexisting(),
        )
        .unwrap(),
        world,
    )
    .unwrap()
}

fn delay(world: &mut World) -> TweenHandle {
    let handle = WorldTween::delay(world, LONG).unwrap();
    acacia_tween::engine::handle_on_complete(&handle, world, |_| {
        black_box(());
    })
    .unwrap();
    handle
}

fn one_shot_sequence(world: &mut World, target: Entity) -> TweenHandle {
    WorldTween::sequence(world)
        .unwrap()
        .join(TweenTarget::local_position_3d(target).unwrap(), END, LONG, coexisting())
        .unwrap()
        .join(
            TweenTarget::local_scale_3d(target).unwrap(),
            Vector3::ZERO,
            LONG,
            coexisting(),
        )
        .unwrap()
        .join(
            TweenTarget::local_rotation_3d(target).unwrap(),
            Quaternion::create_from_axis_angle(Vector3::UNIT_Z, 10f32.to_radians()),
            LONG,
            coexisting(),
        )
        .unwrap()
        .with(coexisting())
        .unwrap()
        .play()
        .unwrap()
}

fn sequence(world: &mut World, target: Entity) -> TweenHandle {
    acacia_tween::engine::clip_play(
        &TweenClip::sequence()
            .join(position(target, LONG))
            .unwrap()
            .join(
                TweenClip::to(
                    TweenTarget::local_scale_3d(target).unwrap(),
                    Vector3::ZERO,
                    LONG,
                    coexisting(),
                )
                .unwrap(),
            )
            .unwrap()
            .join(rotation(target, LONG))
            .unwrap()
            .with(coexisting())
            .unwrap(),
        world,
    )
    .unwrap()
}

fn step(world: &mut World) {
    runtime::advance(world, FRAME, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    TweenPlugin::drain_callbacks(world);
}

fn scheduled_frame(world: &mut World) {
    for phase in [
        TweenUpdatePhase::Update,
        TweenUpdatePhase::FixedUpdate,
        TweenUpdatePhase::LateUpdate,
        TweenUpdatePhase::EarlyUpdate,
    ] {
        for clock in [TweenClock::GAME, TweenClock::REAL] {
            runtime::advance(world, FRAME, clock, phase).unwrap();
        }
    }
    TweenPlugin::drain_callbacks(world);
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn resident_bytes() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap()
        .parse::<u64>()
        .unwrap()
        * 1024
}

#[cfg(target_os = "macos")]
fn resident_bytes() -> u64 {
    let mut task = std::mem::MaybeUninit::<libc::proc_taskinfo>::zeroed();
    let size = i32::try_from(std::mem::size_of::<libc::proc_taskinfo>()).unwrap();
    // SAFETY: `task` points to `size` writable bytes of the exact record
    // requested by `PROC_PIDTASKINFO`, and `getpid` names this process.
    let written = unsafe {
        libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            task.as_mut_ptr().cast(),
            size,
        )
    };
    assert_eq!(written, size, "proc_pidinfo wrote {written} of {size} task-info bytes");
    // SAFETY: the call above wrote the complete record.
    unsafe { task.assume_init() }.pti_resident_size
}

/// `PROCESS_MEMORY_COUNTERS` from `psapi.h`. Only the working set is read;
/// Windows reads `cb` and writes the rest.
#[cfg(target_os = "windows")]
#[repr(C)]
#[derive(Default)]
struct ProcessMemoryCounters {
    _cb: u32,
    _page_fault_count: u32,
    _peak_working_set_size: usize,
    working_set_size: usize,
    _quota_peak_paged_pool_usage: usize,
    _quota_paged_pool_usage: usize,
    _quota_peak_non_paged_pool_usage: usize,
    _quota_non_paged_pool_usage: usize,
    _pagefile_usage: usize,
    _peak_pagefile_usage: usize,
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
#[allow(non_snake_case)]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
    fn K32GetProcessMemoryInfo(process: *mut std::ffi::c_void, counters: *mut ProcessMemoryCounters, size: u32) -> i32;
}

/// The working set, the part of the process's memory that is resident.
#[cfg(target_os = "windows")]
fn resident_bytes() -> u64 {
    let size = u32::try_from(std::mem::size_of::<ProcessMemoryCounters>()).unwrap();
    let mut counters = ProcessMemoryCounters {
        _cb: size,
        ..ProcessMemoryCounters::default()
    };
    // SAFETY: `GetCurrentProcess` returns this process's pseudo-handle, which
    // needs no closing, and `counters` is a writable record of `size` bytes
    // whose first field names that size.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &raw mut counters, size) };
    assert_ne!(
        ok,
        0,
        "K32GetProcessMemoryInfo failed: {}",
        std::io::Error::last_os_error()
    );
    u64::try_from(counters.working_set_size).unwrap()
}

struct Record {
    samples: Vec<u128>,
    /// The first round of starts, before any recycled storage exists.
    cold_ns: u128,
    resident_per_root: u64,
    allocations_per_root: u64,
    bytes_per_root: u64,
}

fn ticking(count: usize, shared: bool, tick: fn(&mut World), mut start: impl FnMut(&mut World, Entity)) -> Record {
    let (mut world, targets) = world(count, shared);
    let before = resident_bytes();
    for &target in &targets {
        start(&mut world, target);
    }
    for _ in 0..WARM_TICKS {
        tick(&mut world);
    }
    let resident_per_root = resident_bytes().saturating_sub(before) / count as u64;
    let samples = (0..TICKS)
        .map(|_| {
            let started = Instant::now();
            tick(&mut world);
            let elapsed = started.elapsed().as_nanos();
            black_box(&world);
            elapsed
        })
        .collect();
    Record {
        samples,
        cold_ns: 0,
        resident_per_root,
        allocations_per_root: 0,
        bytes_per_root: 0,
    }
}

/// Apart from the teardown around it, so an instruction count can name just this.
#[inline(never)]
fn start_all(
    world: &mut World,
    targets: &[Entity],
    handles: &mut Vec<TweenHandle>,
    start: &mut impl FnMut(&mut World, Entity) -> TweenHandle,
) {
    for &target in targets {
        handles.push(start(world, target));
    }
}

fn starting(
    count: usize,
    shared: bool,
    tick_after: bool,
    mut start: impl FnMut(&mut World, Entity) -> TweenHandle,
) -> Record {
    let (mut world, targets) = world(count, shared);
    let mut handles = Vec::with_capacity(count);
    let rounds = ((1usize << 20) / count).clamp(8, 64);
    let mut samples = Vec::with_capacity(rounds);
    let mut cold_ns = 0;
    let (mut allocations_per_root, mut bytes_per_root) = (0, 0);
    for round in 0..=rounds {
        handles.clear();
        let started = Instant::now();
        let allocation = measure_memory_operations(|| {
            start_all(&mut world, &targets, &mut handles, &mut start);
        });
        if tick_after {
            step(&mut world);
        }
        let elapsed = started.elapsed().as_nanos();
        black_box(&world);
        for handle in &handles {
            if acacia_tween::engine::handle_is_active(handle, &world) {
                acacia_tween::engine::handle_kill(handle, &mut world).unwrap();
            }
        }
        TweenPlugin::drain_callbacks(&mut world);
        if round == 0 {
            cold_ns = elapsed;
        } else {
            samples.push(elapsed);
            allocations_per_root = allocation.allocations / count as u64;
            bytes_per_root = allocation.allocated_bytes / count as u64;
        }
    }
    Record {
        samples,
        cold_ns,
        resident_per_root: 0,
        allocations_per_root,
        bytes_per_root,
    }
}

fn eased_curve() -> Curve<f32> {
    Curve::try_normalized(
        &[CurveKey::hermite(0., 0., 0., 0.), CurveKey::hermite(1., 1., 0., 0.)],
        CurveInterpolation::CubicHermite,
    )
    .unwrap()
}

fn measure(case: &str, count: usize) -> Option<Record> {
    let play = |clip: TweenClip, world: &mut World| acacia_tween::engine::clip_play(&clip, world).unwrap();
    let one_line =
        |world: &mut World, target: Entity| WorldTween::position(world, target, END, SHORT, coexisting()).unwrap();
    Some(match case {
        "start" => starting(count, true, false, one_line),
        "start_tick" => starting(count, true, true, one_line),
        "start_all" => starting(count, true, false, all_params),
        "start_distinct" => starting(count, false, false, one_line),
        "start_tick_distinct" => starting(count, false, true, one_line),
        "delay_start" => starting(count, true, false, |w, _| delay(w)),
        "sequence_start" => starting(count, true, false, one_shot_sequence),
        "clip_sequence_start" => starting(count, true, false, sequence),
        "position" => ticking(count, true, step, |w, t| {
            play(position(t, LONG), w);
        }),
        "position_distinct" => ticking(count, false, step, |w, t| {
            play(position(t, LONG), w);
        }),
        "frame_distinct" => ticking(count, false, scheduled_frame, |w, t| {
            play(position(t, LONG), w);
        }),
        "rotation" => ticking(count, true, step, |w, t| {
            play(rotation(t, LONG), w);
        }),
        "custom" => ticking(count, true, step, |w, _| {
            custom(w);
        }),
        "curve" => {
            let curve = eased_curve();
            ticking(count, true, step, |w, t| {
                play(with_curve(t, &curve), w);
            })
        }
        "delay" => ticking(count, true, step, |w, _| {
            delay(w);
        }),
        "sequence" => ticking(count, true, step, |w, t| {
            sequence(w, t);
        }),
        _ => return None,
    })
}

const CASES: [(&str, usize); 21] = [
    ("start", ITERATIONS),
    ("start_tick", ITERATIONS),
    ("start_all", ITERATIONS),
    ("start_distinct", ITERATIONS),
    ("start_tick_distinct", ITERATIONS),
    ("delay_start", ITERATIONS),
    ("sequence_start", SEQUENCES),
    ("clip_sequence_start", SEQUENCES),
    ("position", ITERATIONS),
    ("position", 2048),
    ("position_distinct", ITERATIONS),
    ("position_distinct", 16_384),
    ("position_distinct", 2048),
    ("frame_distinct", ITERATIONS),
    ("frame_distinct", 2048),
    ("rotation", ITERATIONS),
    ("custom", ITERATIONS),
    ("curve", ITERATIONS),
    ("delay", ITERATIONS),
    ("sequence", SEQUENCES),
    ("start", 2048),
];

#[test]
#[ignore = "Explicit scale run; emit measurements outside Git"]
fn scale_costs() {
    let filter = std::env::var("ACACIA_TWEEN_SCALE_CASE").ok();
    for (case, count) in CASES {
        let name = format!("{case}.{count}");
        if filter.as_ref().is_some_and(|filter| *filter != name) {
            continue;
        }
        let Some(mut record) = measure(case, count) else {
            continue;
        };
        record.samples.sort_unstable();
        println!(
            "{{\"case\":\"{name}\",\"count\":{count},\"samples\":{},\"best_ns\":{},\"p50_ns\":{},\"mean_ns\":{},\"cold_ns\":{},\"resident_per_root\":{},\"allocations_per_root\":{},\"bytes_per_root\":{}}}",
            record.samples.len(),
            record.samples[0],
            record.samples[record.samples.len() / 2],
            record.samples.iter().sum::<u128>() / record.samples.len() as u128,
            record.cold_ns,
            record.resident_per_root,
            record.allocations_per_root,
            record.bytes_per_root,
        );
    }
}

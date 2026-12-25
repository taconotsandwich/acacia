//! A GPU clock around the water's cascade update, which the water submits by
//! itself and times nowhere.
//!
//! One submission before it and one after it each write a timestamp. The CPU
//! prepares the cascades between them, and a GPU with nothing to do would
//! count that wait too. So the first submission also copies a buffer to and
//! fro, for longer than the CPU takes: the GPU then goes from the copies
//! straight to the cascades. A frame whose copies ended too early is drawn
//! again with more of them.
//!
//! The cascades cannot start while the copies run. Every copy but the short
//! last one is followed by a barrier between transfers, which the cascades'
//! own transfers wait for as well, and their dispatches wait for those.

use acacia_app::App;
use acacia_ecs::{Phase, Resource, World};
use acacia_gpu::api::{Buffer, CommandEncoderDescriptor};
use acacia_gpu::{GpuDevice, TimestampQueryPool};
use acacia_rhi::{BufferDescriptor, BufferUsages, SubmissionId};

use crate::frame_room;

const WATER_SET: &str = "WaterGpu";
const START_SET: &str = "WaterClockStart";
const STOP_SET: &str = "WaterClockStop";

const LOAD_BYTES: u64 = 64 << 20;
const MOST_COPIES: u32 = 4096;

struct CascadeClock {
    timestamps: TimestampQueryPool,
    load: [Buffer; 2],
    /// Pairs of copies the load is made of.
    copies: u32,
    started: Option<SubmissionId>,
    stopped: Option<SubmissionId>,
    /// Whether the load still ran when the last submission was made.
    busy: bool,
}

impl Resource for CascadeClock {}

pub(crate) fn install_clock(app: &mut App, gpu: &GpuDevice) {
    let buffer = |label| {
        let usage = BufferUsages::COPY_SRC | BufferUsages::COPY_DST;
        gpu.create_buffer(&BufferDescriptor::labeled(label, LOAD_BYTES, usage))
            .expect("a buffer for the load")
    };
    app.world.insert_resource(CascadeClock {
        timestamps: TimestampQueryPool::new(gpu, 1).expect("GPU timestamps required for timing"),
        load: [buffer("clock load a"), buffer("clock load b")],
        copies: 4,
        started: None,
        stopped: None,
        busy: false,
    });
    app.add_exclusive_system_to_set(Phase::PreRender, START_SET, start);
    app.add_exclusive_system_to_set(Phase::PreRender, STOP_SET, stop);
    app.schedule
        .configure_set_order(Phase::PreRender, "CollectDrawLists", START_SET)
        .configure_set_order(Phase::PreRender, START_SET, WATER_SET)
        .configure_set_order(Phase::PreRender, WATER_SET, STOP_SET);
}

fn start(world: &mut World) {
    let gpu = world.resource::<GpuDevice>().clone();
    let mut clock = world.resource_mut::<CascadeClock>();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("water clock start"),
    });
    let [a, b] = &clock.load;
    for _ in 0..clock.copies {
        encoder.copy_buffer_to_buffer(a, 0, b, 0, LOAD_BYTES);
        encoder.copy_buffer_to_buffer(b, 0, a, 0, LOAD_BYTES);
    }
    encoder.copy_buffer_to_buffer(a, 0, b, 0, 16);
    clock.timestamps.write_timestamp(&mut encoder, 0);
    clock.started = Some(gpu.submit(encoder.finish()).expect("the clock starts"));
}

fn stop(world: &mut World) {
    let gpu = world.resource::<GpuDevice>().clone();
    let mut clock = world.resource_mut::<CascadeClock>();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("water clock stop"),
    });
    clock.timestamps.write_timestamp(&mut encoder, 1);
    clock.stopped = Some(gpu.submit(encoder.finish()).expect("the clock stops"));
    let progress = gpu.poll().expect("the clock's submissions are followed");
    clock.busy = progress.latest_completed < clock.started;
}

/// Draw the next frame. Returns the nanoseconds the GPU took between the two
/// timestamps, with no wait for the CPU among them, after a check that it was
/// given `between` submissions there.
pub(crate) fn next_frame(app: &mut App, gpu: &GpuDevice, between: u64) -> f64 {
    let period = TimestampQueryPool::timestamp_period_ns(gpu).expect("a timestamp period");
    loop {
        frame_room::next_frame(app, gpu);
        let mut clock = app.world.resource_mut::<CascadeClock>();
        let started = clock.started.take().expect("the clock started in the frame");
        let stopped = clock.stopped.take().expect("the clock stopped in the frame");
        assert_eq!(stopped.value() - started.value() - 1, between, "submissions timed");
        let times = clock.timestamps.read_completed(gpu, 2, stopped);
        let times = times.expect("the timestamps are read").expect("the frame completed");
        if clock.busy {
            let ticks = times.values[1].checked_sub(times.values[0]);
            return ticks.expect("the second timestamp is the later one") as f64 * f64::from(period);
        }
        clock.copies *= 2;
        assert!(
            clock.copies <= MOST_COPIES,
            "the GPU ends every load before the CPU is ready"
        );
    }
}

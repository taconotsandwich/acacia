use acacia_test::TestLog;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub(super) struct CapturedLogs(Arc<Mutex<Capture>>);
#[derive(Default)]
struct Capture {
    incomplete: bool,
    logs: Vec<TestLog>,
    frame: u64,
    fixed_tick: u64,
}
struct WorldLogCapture {
    sink: CapturedLogs,
    frame: u64,
    next_id: u64,
}
impl acacia_ecs::Resource for WorldLogCapture {}

pub fn prepare_frame(world: &mut acacia_ecs::World, frame: u64) {
    if let Some(capture) = world.get_resource_mut::<WorldLogCapture>() {
        capture.frame = frame;
    }
}

pub fn capture_logs(world: &mut acacia_ecs::World) {
    let Some(next_id) = world
        .get_resource::<WorldLogCapture>()
        .map(|capture| capture.next_id)
    else {
        return;
    };
    let collected = acacia_app::console_plugin::collect_logs_since(world, next_id);
    let fixed_tick = world
        .get_resource::<acacia_ecs::FixedTimestep>()
        .map_or(0, |fixed| fixed.tick_count);
    let capture = world.resource_mut::<WorldLogCapture>();
    capture.next_id = collected.next_id;
    let mut sink = capture
        .sink
        .0
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    sink.frame = capture.frame;
    sink.fixed_tick = fixed_tick;
    sink.incomplete |= !collected.complete;
    sink.logs.extend(collected.entries.into_iter().map(|log| {
        use acacia_console::LogLevel;
        let level = match log.level {
            LogLevel::Warning => "warning",
            LogLevel::Error | LogLevel::Assert => "error",
            LogLevel::Verbose | LogLevel::Log => "info",
        };
        TestLog {
            frame: capture.frame,
            level: level.into(),
            message: log.message.to_string(),
        }
    }));
}

pub fn observes_logs(world: &acacia_ecs::World) -> bool {
    world.get_resource::<WorldLogCapture>().is_some()
}

impl CapturedLogs {
    pub(super) fn install(&self, app: &mut acacia_app::App) {
        if app
            .world
            .get_resource::<acacia_app::console_plugin::LogStoreResource>()
            .is_none()
        {
            app.add_plugin(acacia_app::ConsolePlugin);
        }
        app.world.insert_resource(WorldLogCapture {
            sink: self.clone(),
            frame: 0,
            next_id: 0,
        });
    }

    pub(super) fn collect(&self, logs: &mut Vec<TestLog>) {
        logs.append(
            &mut self
                .0
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .logs,
        );
    }

    pub(super) fn clock(&self) -> (u64, u64) {
        let capture = self.0.lock().unwrap_or_else(|error| error.into_inner());
        (capture.frame, capture.fixed_tick)
    }

    pub(super) fn complete(&self) -> bool {
        !self
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .incomplete
    }
}

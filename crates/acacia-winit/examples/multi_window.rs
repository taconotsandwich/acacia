use acacia_app::{App, PlayerConfig};
use acacia_ecs::{Phase, Resource};
use acacia_gpu::GpuPlugin;
use acacia_window::{WindowCommands, WindowDescriptor, Windows};
use acacia_winit::{WinitPlugin, run_winit};

#[derive(Default)]
struct MultiWindowDemoState {
    queued_secondary: bool,
}

impl Resource for MultiWindowDemoState {}

fn main() -> Result<(), acacia_winit::WinitError> {
    let mut app = App::new();
    app.add_resource(PlayerConfig {
        default_width: 900,
        default_height: 520,
        target_frame_rate: 30,
        ..PlayerConfig::default()
    });
    app.add_plugin(WinitPlugin);
    app.add_plugin(GpuPlugin);
    app.add_resource(MultiWindowDemoState::default());
    app.add_exclusive_system(Phase::Update, queue_secondary_window_once);
    run_winit(app)
}

fn queue_secondary_window_once(world: &mut acacia_ecs::World) {
    let queued = world
        .get_resource::<MultiWindowDemoState>()
        .map(|state| state.queued_secondary)
        .unwrap_or(false);
    if queued {
        return;
    }

    let descriptor = WindowDescriptor {
        title: "Acacia Secondary Window QA".to_string(),
        width: 520,
        height: 320,
        ..WindowDescriptor::default()
    };
    let id = world.resource_mut::<Windows>().create(&descriptor);
    world
        .resource_mut::<WindowCommands>()
        .create_for(id, descriptor);
    world
        .resource_mut::<MultiWindowDemoState>()
        .queued_secondary = true;
}

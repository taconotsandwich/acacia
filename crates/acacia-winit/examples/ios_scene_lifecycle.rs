//! Minimal archive for the opt-in packaged UIKit lifecycle regression.
//! Build with --target aarch64-apple-ios-sim --example ios_scene_lifecycle.
//! It uses the real window/surface backend, without assets, scripts, or a camera.

#[cfg(target_os = "ios")]
mod probe {
    use std::io::Write;

    use acacia_app::{App, PlayerConfig, SettingsProvider};
    use acacia_ecs::{Phase, Resource, World};
    use acacia_gpu::api::{
        CommandEncoderDescriptor, RenderPassColorAttachment, RenderPassDescriptor,
    };
    use acacia_gpu::{Color, GpuDevice, GpuPlugin, LoadOp, Operations, StoreOp, TextureStore};
    use acacia_render::FrameTarget;
    use acacia_window::{WindowInputFrames, WindowState};
    use acacia_winit::{run_winit, WinitPlugin};

    #[derive(Default)]
    struct Probe {
        frames: u64,
        resumptions: u64,
        size: (u32, u32),
    }
    impl Resource for Probe {}

    fn record(message: std::fmt::Arguments<'_>) {
        // Persist evidence after a console collector disconnects. In particular,
        // a closed stderr pipe must not turn a successful probe into a panic.
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(std::env::temp_dir().join("ios-scene-lifecycle.log"))
        {
            let _ = writeln!(file, "{message}");
        }
        let _ = writeln!(std::io::stderr(), "{message}");
    }

    fn update(world: &mut World) {
        if world
            .resource::<WindowInputFrames>()
            .iter()
            .any(|(_, frame)| frame.focus_lost())
        {
            let probe = world.resource_mut::<Probe>();
            probe.resumptions += 1;
            record(format_args!(
                "IOS_SCENE_PROBE resumed={} frames={}",
                probe.resumptions, probe.frames
            ));
        }
    }

    fn render(world: &mut World) {
        let size = {
            let target = world.resource::<FrameTarget>();
            let window = world.resource::<WindowState>();
            assert!(target.width > 0 && target.height > 0);
            assert_eq!((target.width, target.height), (window.width, window.height));
            let size = (target.width, target.height);
            let gpu = world.resource::<GpuDevice>();
            let textures = world.resource::<TextureStore>();
            let view = textures.view(target.texture).unwrap();
            let resumed = world.resource::<Probe>().resumptions > 0;
            let color = if resumed {
                Color {
                    r: 0.8,
                    g: 0.3,
                    b: 0.1,
                    a: 1.0,
                }
            } else {
                Color {
                    r: 0.1,
                    g: 0.6,
                    b: 0.8,
                    a: 1.0,
                }
            };
            let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
                label: Some("ios_scene_probe"),
            });
            {
                let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
                    label: Some("ios_scene_probe"),
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: Operations {
                            load: LoadOp::Clear(color),
                            store: StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
            }
            gpu.submit(encoder.finish()).unwrap();
            size
        };
        let probe = world.resource_mut::<Probe>();
        probe.frames += 1;
        if probe.size != size || probe.frames % 60 == 0 {
            probe.size = size;
            record(format_args!(
                "IOS_SCENE_PROBE submitted={} size={}x{} resumptions={}",
                probe.frames, size.0, size.1, probe.resumptions
            ));
        }
    }

    pub fn run() -> i32 {
        std::panic::set_hook(Box::new(|panic| record(format_args!("{panic}"))));
        static STARTUPS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        assert_eq!(
            STARTUPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            0
        );
        record(format_args!("IOS_SCENE_PROBE startup"));
        if std::env::args().any(|arg| arg == "--ios-headless-probe") {
            record(format_args!("IOS_SCENE_PROBE headless-result=0"));
            return 0;
        }
        let mut app = App::new();
        PlayerConfig {
            target_frame_rate: 15,
            ..Default::default()
        }
        .prepare_apply(&app.world)
        .unwrap()(&mut app.world);
        app.add_plugin(WinitPlugin);
        app.add_plugin(GpuPlugin);
        app.add_resource(Probe::default());
        app.add_exclusive_system(Phase::Update, update);
        app.add_exclusive_system(Phase::Render, render);
        run_winit(app).unwrap();
        0
    }
}

#[cfg(target_os = "ios")]
#[no_mangle]
pub extern "C" fn acacia_runtime_run_native() -> i32 {
    probe::run()
}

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
    use acacia_window::{WindowInputFrames, WindowMouseButton, WindowState, PRIMARY_WINDOW_ID};
    use acacia_winit::{run_winit, WinitPlugin};

    #[derive(Default)]
    struct Probe {
        frames: u64,
        resumptions: u64,
        taps: u64,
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
        let (lost_focus, focused, taps) = {
            let frames = world.resource::<WindowInputFrames>();
            let Some(frame) = frames.get(PRIMARY_WINDOW_ID) else {
                return;
            };
            let mut taps = 0;
            let window = world.resource::<WindowState>();
            for pointer in frame.pointers() {
                if frame.focus_lost() {
                    assert!(
                        pointer.buttons().is_empty(),
                        "held input survived suspension"
                    );
                } else if frame.focused() {
                    for edge in pointer.transitions() {
                        if edge.button == WindowMouseButton::Left && !edge.pressed {
                            let [x, y] = pointer.position();
                            assert!((0.0..=window.width as f32).contains(&x));
                            assert!((0.0..=window.height as f32).contains(&y));
                            taps += 1;
                            record(format_args!("IOS_SCENE_PROBE tap={x},{y}"));
                        }
                    }
                }
            }
            (frame.focus_lost(), frame.focused(), taps)
        };
        world.resource_mut::<Probe>().taps += taps;
        if lost_focus {
            let probe = world.resource_mut::<Probe>();
            probe.resumptions += 1;
            record(format_args!(
                "IOS_SCENE_PROBE resumed={} frames={} focused={focused} taps={}",
                probe.resumptions, probe.frames, probe.taps,
            ));
        }
        if world.resource::<Probe>().resumptions > 0 {
            assert!(focused, "scene resumed without restoring input focus");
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
            let probe = world.resource::<Probe>();
            let color = if probe.resumptions > 0 {
                Color {
                    r: 0.8,
                    g: if probe.taps.is_multiple_of(2) {
                        0.3
                    } else {
                        0.6
                    },
                    b: 0.1,
                    a: 1.0,
                }
            } else {
                Color {
                    r: 0.1,
                    g: if probe.taps.is_multiple_of(2) {
                        0.6
                    } else {
                        0.3
                    },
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
        if probe.size != size || probe.frames.is_multiple_of(60) {
            probe.size = size;
            record(format_args!(
                "IOS_SCENE_PROBE submitted={} size={}x{} resumptions={} taps={}",
                probe.frames, size.0, size.1, probe.resumptions, probe.taps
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
        record(format_args!(
            "IOS_SCENE_PROBE startup pid={}",
            std::process::id()
        ));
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
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_run_native() -> i32 {
    probe::run()
}

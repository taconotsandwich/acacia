//! A headless game in a real child: it plays as a packaged headless player
//! does, without a picture, an audio output or an input device.

use acacia_editor_play::backend_contract::minimal_world;
use acacia_editor_play::{PlayChild, PlayLaunchValue, PlayModeBackend, PlaySessionStart, PlayViewport};
use acacia_project::play_plan::InstanceView;

/// The launch value a plan gives a headless client.
pub(crate) fn launch_values() -> [PlayLaunchValue; 1] {
    [PlayLaunchValue::new("instance.view", "headless")]
}

/// `source`, whose script publishes the view its game is given under `key` in
/// every update.
pub(crate) fn publishing_view(source: &str, key: &str) -> String {
    let publishing = source.replace(
        "self.ticks += 1;",
        &format!(
            r#"self.ticks += 1;
        {{
            let mut values = cx.resource_mut::<acacia::app::LaunchValues>().unwrap();
            let view = values.get("instance.view").unwrap_or("none").to_owned();
            values.publish("{key}", view).unwrap();
        }}"#
        ),
    );
    assert_ne!(publishing, source);
    publishing
}

/// Play one frame, in which the game publishes its headless view under `key`,
/// and find that it has no picture to show.
pub(crate) fn assert_plays_without_a_picture(backend: &mut PlayChild, start: PlaySessionStart<'_>, key: &str) {
    let stepped = backend.step(1).unwrap();
    let published: Vec<_> = stepped
        .published_values
        .iter()
        .map(|published| (published.key.as_str(), published.value.as_str()))
        .collect();
    assert_eq!(published, [(key, "headless")]);
    assert_has_no_picture(backend, start);
}

fn assert_has_no_picture(backend: &mut PlayChild, start: PlaySessionStart<'_>) {
    let output = start.project_root.join("frame.png");
    let error = backend
        .render_frame(start.world, start.project_root, 32, 32, &output)
        .unwrap_err()
        .to_string();
    assert!(error.contains("this game has no picture"), "{error}");
    assert!(!output.exists());
    assert_eq!(backend.camera_status(), None);
}

fn project(manifest: &str) -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("acacia.toml"), manifest).unwrap();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).unwrap();
    let _ = write.manifest_mut(&acacia_asset::ImportTarget::editor());
    write.commit().unwrap();
    project
}

#[test]
fn the_shipped_child_plays_a_headless_game_and_refuses_an_unknown_view() {
    crate::initialize_editor_registry();
    let project = project("[project]\nname = \"headless-test\"\n[engine.packages]\nenabled = []\n");
    let root = project.path().canonicalize().unwrap();
    let world = minimal_world();
    let headless = launch_values();
    let start = PlaySessionStart {
        launch_values: &headless,
        view: InstanceView::Headless,
        ..PlaySessionStart::new(&world, &root)
    };
    let mut backend = PlayChild::new();
    backend
        .set_viewport(PlayViewport {
            width: 640,
            height: 360,
            scale_factor: 2.0,
            focused: true,
        })
        .unwrap();

    let error = backend
        .enter(PlaySessionStart {
            launch_values: &[PlayLaunchValue::new("instance.view", "offscreen")],
            ..start
        })
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("instance.view: must be `window` or `headless`"),
        "{error}"
    );

    backend.enter(start).unwrap();
    assert_eq!(backend.step(2).unwrap().frame, 2);
    assert_has_no_picture(&mut backend, start);
    backend.exit().unwrap();
    assert!(!backend.is_active());
}

/// The child links the renderer, the mixer and the input package, and the
/// project enables them.
#[cfg(all(
    target_os = "linux",
    feature = "editor-package-acacia-audio",
    feature = "editor-package-acacia-input",
    feature = "editor-package-acacia-physics2d",
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-window",
))]
#[test]
fn a_headless_child_opens_no_device_and_its_physics_runs() {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use acacia_editor_play::ipc_backend::IpcPlayBackend;

    /// The devices the process `child` holds open.
    fn open_devices(child: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(child.join("fd"))
            .unwrap()
            .filter_map(|descriptor| std::fs::read_link(descriptor.unwrap().path()).ok())
            .filter(|file| {
                ["/dev/dri", "/dev/nvidia", "/dev/snd", "/dev/input"]
                    .iter()
                    .any(|device| file.to_string_lossy().starts_with(device))
            })
            .collect()
    }

    /// The threads of `child` that poll gamepads, feed an audio output or draw.
    fn device_threads(child: &Path) -> Vec<String> {
        std::fs::read_dir(child.join("task"))
            .unwrap()
            .map(|thread| std::fs::read_to_string(thread.unwrap().path().join("comm")).unwrap())
            .filter(|name| {
                ["gilrs", "cpal", "alsa", "llvmpipe", "pipeline-compil"]
                    .iter()
                    .any(|device| name.starts_with(device))
            })
            .collect()
    }

    crate::initialize_editor_registry();
    let project = project(
        r#"
[project]
name = "headless-devices-test"
[engine.packages]
enabled = ["acacia-audio", "acacia-input", "acacia-physics2d", "acacia-rendering2d", "acacia-window"]
"#,
    );
    let root = project.path().canonicalize().unwrap();
    let world = acacia_node::parse_node_file(&format!(
        r#"
[node_file]
id = "11000000-0000-0000-0000-000000000000"
name = "falling"
format_version = {node_format}
[[node]]
id = "11000000-0000-0000-0000-000000000001"
name = "Camera"
dimension = "2d"
[node.components.Camera2D]
[[node]]
id = "11000000-0000-0000-0000-000000000002"
name = "Ball"
dimension = "2d"
[node.transform_2d]
position = [0.0, 100.0]
rotation = 0.0
scale = [1.0, 1.0]
[node.components.Rigidbody2D]
body_type = "Dynamic"
gravity_scale = 1.0
linear_damping = 0.0
angular_damping = 0.05
freeze_rotation = false
freeze_position = [false, false]
ccd_enabled = false
[node.components.Collider2D.shape]
type = "Circle"
radius = 0.5
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    ))
    .unwrap();
    let mut backend =
        IpcPlayBackend::spawn_with_timeout(&crate::play_child(), Duration::from_secs(120)).expect("the child spawns");
    backend
        .enter(PlaySessionStart {
            launch_values: &launch_values(),
            view: InstanceView::Headless,
            ..PlaySessionStart::new(&world, &root)
        })
        .unwrap();
    backend.step(1).unwrap();
    // A frame's fixed steps cover the time since the one before it.
    std::thread::sleep(Duration::from_millis(100));
    backend.step(1).unwrap();

    let child = PathBuf::from(format!("/proc/{}", backend.child_id().unwrap()));
    assert_eq!(open_devices(&child), Vec::<PathBuf>::new());
    assert_eq!(device_threads(&child), [""; 0]);
    let snapshot = backend.snapshot().unwrap();
    let ball = snapshot.nodes.iter().find(|node| node.name.as_ref() == "Ball").unwrap();
    let height = ball.transform_2d.as_ref().unwrap().position[1];
    assert!(height < 100.0, "the ball falls: {height}");
    assert!(backend.shutdown().unwrap().unwrap().success());
}

//! The comparison's steps: staging and building the project's copy, and
//! capturing one frame of either side on the controlled clock.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use acacia_app::ControlledClock;
use acacia_editor::play::PlayViewport;
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorState;
use acacia_editor_host::render_coordinator::{RenderCoordinator, VisibleRenderers};
use acacia_editor_play::PlayChild;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_native_libs::{needed_libraries, pinned_library_dirs, stage_libraries};
use acacia_paths::install::{Bundle, InstallLayout, Tool};
use acacia_render::frame_target::{FrameTarget, FrameTargetDescriptor};
use acacia_rendering_editor::viewport::ViewportRenderer;

use super::{HEIGHT, WIDTH, graphics};

/// The clock the controlled play child steps Play on.
const CLOCK: ControlledClock = ControlledClock {
    frame_delta: 1.0 / 60.0,
    fixed_delta: None,
};
const PRESENTED_TIMEOUT: Duration = Duration::from_secs(30);

/// The CLI's name for this host's target, and its platform package.
#[cfg(target_os = "macos")]
const HOST: (&str, &str) = ("macos", "acacia-platform-macos");
#[cfg(windows)]
const HOST: (&str, &str) = ("windows", "acacia-platform-windows");
#[cfg(not(any(target_os = "macos", windows)))]
const HOST: (&str, &str) = ("linux", "acacia-platform-linux");

/// Copy `source` to `project`, leaving out its history and its builds, then
/// enable this host's platform package and pin the adapter class. Copying
/// over an earlier run's copy keeps the files the source no longer has.
pub(super) fn stage(source: &Path, project: &Path, software: bool) {
    copy_tree(source, project, true);
    let path = acacia_project::manifest::find_project_manifest(project).expect("find the project manifest");
    let text = std::fs::read_to_string(&path).expect("read the project manifest");
    let mut manifest: toml::Table = toml::from_str(&text).expect("parse the project manifest");
    let enabled = table(table(&mut manifest, "engine"), "packages")
        .entry("enabled")
        .or_insert(toml::Value::Array(Vec::new()))
        .as_array_mut()
        .expect("engine.packages.enabled is an array");
    for package in ["acacia-platform-build", HOST.1] {
        if !enabled.iter().any(|name| name.as_str() == Some(package)) {
            enabled.push(package.into());
        }
    }
    let policy = if software { "require" } else { "forbid" };
    table(&mut manifest, "graphics").insert("software_adapter".to_owned(), policy.into());
    let text = toml::to_string(&manifest).expect("serialize the project manifest");
    std::fs::write(&path, text).expect("write the project manifest");
}

/// `parent`'s table under `key`, made empty when the manifest has none.
fn table<'a>(parent: &'a mut toml::Table, key: &str) -> &'a mut toml::Table {
    parent
        .entry(key)
        .or_insert(toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .unwrap_or_else(|| panic!("`{key}` in the project manifest is a table"))
}

fn copy_tree(from: &Path, to: &Path, top: bool) {
    std::fs::create_dir_all(to).unwrap_or_else(|error| panic!("create {}: {error}", to.display()));
    for entry in std::fs::read_dir(from).unwrap_or_else(|error| panic!("read {}: {error}", from.display())) {
        let entry = entry.expect("a project entry");
        let name = entry.file_name();
        if name == ".git" || (top && name == "builds") {
            continue;
        }
        let (source, destination) = (entry.path(), to.join(&name));
        if entry.file_type().expect("the entry's type").is_dir() {
            copy_tree(&source, &destination, false);
        } else {
            std::fs::copy(&source, &destination)
                .unwrap_or_else(|error| panic!("copy {} to {}: {error}", source.display(), destination.display()));
        }
    }
}

/// Build the player for this host with the CLI at `cli`, as a user does.
/// The CLI finds its import worker and native libraries through the
/// `acacia-paths` prefix bundle layout (`bin/` and `lib/`).
pub(super) fn build_player(project: &Path, tools: &Path, cli: &Path, worker: &Path) {
    let bundle = Bundle::prefix(tools.to_path_buf());
    let host = |executable: &Path, tool: Tool| {
        let hosted = bundle.tool(tool);
        if let Some(parent) = hosted.parent() {
            std::fs::create_dir_all(parent).unwrap_or_else(|error| panic!("create {}: {error}", parent.display()));
        }
        std::fs::copy(executable, &hosted).unwrap_or_else(|error| panic!("host {}: {error}", executable.display()));
        hosted
    };
    let hosted_cli = host(cli, Tool::Cli);
    let hosted_worker = host(worker, Tool::ImportWorker);
    let mut search_dirs = pinned_library_dirs(std::env::var_os("LD_LIBRARY_PATH").as_deref());
    for source in [cli, worker] {
        if let Some(InstallLayout::Bundle(source_bundle)) = InstallLayout::of_executable(source) {
            let source_libs = source_bundle.native_libs_dir();
            if source_libs.is_dir() && !search_dirs.contains(&source_libs) {
                search_dirs.push(source_libs);
            }
        }
    }
    let libs = needed_libraries(&[hosted_cli.clone(), hosted_worker], &search_dirs)
        .unwrap_or_else(|error| panic!("collect native libraries for player tools: {error}"));
    stage_libraries(&libs, &bundle.native_libs_dir())
        .unwrap_or_else(|error| panic!("stage native libraries for player tools: {error}"));
    let status = Command::new(&hosted_cli)
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .env_remove("CARGO_BUILD_TARGET")
        .arg("build")
        .arg("--project")
        .arg(project)
        .args(["--target", HOST.0, "--profile", "dev"])
        .status()
        .unwrap_or_else(|error| panic!("run {}: {error}", hosted_cli.display()));
    assert!(status.success(), "the CLI build failed: {status}");
}

/// Build the project's scripts as the editor's Build Scripts does before
/// Play: its Rust plugins into the play image, then its C# scripts and
/// editor plugins when it has any.
pub(super) fn build_scripts(project: &Path) {
    let manifest = acacia_project::manifest::ProjectManifest::load(project).expect("load the project manifest");
    acacia_project::native_plugins::build_runtime_plugins(
        project,
        &manifest,
        acacia_asset::RuntimeRole::Client,
        &|| false,
    )
    .expect("build the project's Rust plugins");
    if !acacia_editor::project::project_builds_scripts(project).expect("read what the project's scripts build") {
        return;
    }
    let params =
        acacia_editor::project::prepare_build_scripts_params(project.to_str().expect("the project path is UTF-8"))
            .expect("the script build's parameters");
    acacia_editor::project::run_build_scripts_blocking(
        &params,
        &acacia_editor::project::BuildCancelHandle::default(),
        |_| {},
    )
    .expect("build the project's scripts");
}

/// Frame `frame` of the player booted from the CLI-built data.
pub(super) fn player(project: &Path, frame: u32) -> Vec<u8> {
    let data = built_data(project);
    let gpu = GpuDevice::new_with_config(&graphics()).expect("open the graphics device");
    let shaders = acacia_editor_shaders::editor_shader_library();
    let mut app = acacia_runtime::build_app(
        acacia_runtime::AppBoot::at(&data)
            .graphics(acacia_runtime::PlayerGraphics::Device { device: gpu, shaders })
            .prepare(|app, _| {
                acacia_runtime::apply_controlled_clock(app, CLOCK).map_err(|error| error.to_string())?;
                // A project with the window package sizes its window too.
                if let Some(mut window) = app.world.get_resource_mut::<acacia_window::WindowState>() {
                    window.width = WIDTH;
                    window.height = HEIGHT;
                    window.focused = true;
                    let primary = window.clone();
                    app.world
                        .resource_mut::<acacia_window::Windows>()
                        .sync_primary_state(&primary);
                }
                app.world.insert_resource(acacia_render::ScreenSize::new(WIDTH, HEIGHT));
                let gpu = app.world.resource::<GpuDevice>().clone();
                let mut textures = app.world.resource_mut::<TextureStore>();
                let target = FrameTargetDescriptor::game_view(WIDTH, HEIGHT)
                    .with_debug_readback()
                    .create(&gpu, &mut textures);
                app.world.insert_resource(target);
                Ok(())
            }),
    )
    .unwrap_or_else(|error| panic!("boot the built player: {error}"));
    for _ in 0..frame {
        CLOCK.advance(&mut app);
        app.update();
    }
    assert_eq!(app.world.resource::<acacia_app::Time>().frame_count(), u64::from(frame));
    let gpu = app.world.resource::<GpuDevice>().clone();
    let target = app.world.resource::<FrameTarget>();
    let textures = app.world.resource::<TextureStore>();
    let texture = textures.texture(target.texture).expect("the frame target");
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(&gpu, texture, WIDTH, HEIGHT));
    drop((textures, target));
    app.shutdown().expect("stop the player's services");
    pixels
}

/// The one data folder the CLI built for this host.
fn built_data(project: &Path) -> PathBuf {
    let data: Vec<_> = std::fs::read_dir(project.join("builds/client"))
        .expect("the CLI's builds")
        .map(|entry| entry.expect("a build").path().join("dev/linked/data"))
        .filter(|data| data.join("runtime.bin").is_file())
        .collect();
    let [data] = <[PathBuf; 1]>::try_from(data).unwrap_or_else(|data| panic!("one built data folder, not {data:?}"));
    data
}

/// Frame `frame` of the Game View, with Play paused at entry and stepped one
/// frame at a time through the play child `ACACIA_PLAY_CHILD_PATH` names.
pub(super) fn play(project: &Path, frame: u32) -> Vec<u8> {
    crate::initialize_editor_registry();
    // This capture stands in for the editor: it takes the managed editor
    // build the harness staged as the editor's entry point takes the user's.
    acacia_editor::project::EnvOverrides::read(|name| std::env::var_os(name)).install();
    let mut state = EditorState::default();
    acacia_editor::project::open_project_into_state(&mut state, project, None)
        .expect("open the project and import it for the editor");
    let mut session = EditorSession::from_state(state);
    session
        .install_play_backend(PlayChild::new())
        .expect("install the play child");
    let gpu = GpuDevice::new_with_config(&graphics()).expect("open the graphics device");
    let renderer = || ViewportRenderer::new_with_gpu(1, 1, gpu.clone());
    let game_view = renderer();
    session.set_play_frame_exporter(
        game_view
            .frame_slot_exporter()
            .expect("the Game View makes textures to share"),
    );
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(renderer()),
            asset_preview: Box::new(renderer()),
            game_view: Box::new(game_view),
        }),
        0,
    );
    session
        .set_play_viewport(PlayViewport {
            width: WIDTH,
            height: HEIGHT,
            ..PlayViewport::default()
        })
        .expect("size the Game View");
    session.enter_play_mode().expect("enter Play");
    session.pause_play_mode().expect("pause before Play runs on its own");
    assert_eq!(session.play_status().frame, 0);
    for stepped in 1..=frame {
        session.step_play_mode(1).expect("step Play");
        assert_eq!(session.play_status().frame, u64::from(stepped));
        let deadline = Instant::now() + PRESENTED_TIMEOUT;
        while session.play_frames().expect("Play presents frames").newest_sequence() < u64::from(stepped) {
            assert!(Instant::now() < deadline, "frame {stepped} was never presented");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    let (pixels, width, height) = render
        .capture_session_game_view(&mut session, Some(WIDTH), Some(HEIGHT))
        .unwrap_or_else(|error| panic!("capture the Game View: {error}"));
    assert_eq!((width, height), (WIDTH, HEIGHT));
    assert_eq!(
        session.play_status().frame,
        u64::from(frame),
        "the capture stepped Play"
    );
    session.exit_play_mode().expect("exit Play");
    render.shutdown();
    pixels
}

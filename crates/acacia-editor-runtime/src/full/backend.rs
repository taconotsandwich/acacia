use std::path::Path;

use acacia_editor_play::{
    LiveNodeEdit, NavBakeParams, NavBakeReport, PlayError, PlayInput, PlayInputState, PlayLog,
    PlayModeBackend, PlayStepResult, PlayUiCanvasSnapshot, PlayViewport, PlayWorldDiff,
    PlayWorldQuery, PresentTarget, RenderedFrame, ScriptReloadResult, SharedFrameSlots,
};
use acacia_node::{load_node_file_into_world, NodeComponentRegistry, NodeData, NodeFile};
use acacia_paths::AcaciaPaths;
use acacia_runtime::PlayerComposition;
use acacia_scripting_core::field_map::{load_named_field_map, FieldMapResource};
use acacia_scripting_ffi::ffi::{
    application::install_editor_play_native_payload_paths, debug::set_current_frame,
};

use super::{
    input, live_world, logs, navmesh, offscreen_render, project_config, script_command,
    script_reload, ui_bridge, world_node, OwnedApp, PlaySession, RuntimePlayBackend, SCRIPTS_DIR,
};

impl RuntimePlayBackend {
    fn build_session_app(
        &self,
        managed: bool,
        _root: &Path,
    ) -> Result<(acacia_app::App, Option<PlayerComposition>), PlayError> {
        #[cfg(feature = "editor-package-acacia-rendering")]
        if let Some(graphics) = self.player_graphics(_root)? {
            let (app, composition) =
                super::present::build_player_app(_root, managed, self.game_screen(), &graphics)?;
            return Ok((app, Some(composition)));
        }
        #[allow(unused_mut)]
        let mut app = if managed {
            Self::build_scripting_app()
        } else {
            Self::build_app()
        };
        #[cfg(all(feature = "project-tests", feature = "editor-package-acacia-rendering"))]
        if let Some(config) = self.test_graphics(_root)? {
            app.add_resource(config);
        }
        Ok((app, None))
    }

    /// The graphics of a session that draws the game through the player's
    /// own assembly: one presenting into the Game View, or a project test
    /// that captures offscreen.
    #[cfg(feature = "editor-package-acacia-rendering")]
    fn player_graphics(
        &self,
        root: &Path,
    ) -> Result<Option<acacia_gpu::GraphicsConfig>, PlayError> {
        if self.present.is_some() {
            return super::present::graphics_config(root).map(Some);
        }
        #[cfg(feature = "project-tests")]
        if self.test_offscreen {
            return self.test_graphics(root);
        }
        Ok(None)
    }

    /// The project's graphics on the adapter a project test asks for.
    #[cfg(all(feature = "project-tests", feature = "editor-package-acacia-rendering"))]
    fn test_graphics(&self, root: &Path) -> Result<Option<acacia_gpu::GraphicsConfig>, PlayError> {
        if self.test_host.is_none() {
            return Ok(None);
        }
        let mut config = project_config::graphics_config(root)?;
        if let Some(adapter) = self.test_gpu_adapter {
            config.adapter.software = match adapter {
                acacia_test::TestGpuAdapter::Hardware => acacia_gpu::SoftwareAdapterPolicy::Forbid,
                acacia_test::TestGpuAdapter::Software => acacia_gpu::SoftwareAdapterPolicy::Require,
            };
        }
        Ok(Some(config))
    }

    pub(super) fn enter_with(
        &mut self,
        node_file: &NodeFile,
        project_root: &Path,
        install: impl FnOnce(&mut acacia_app::App) -> Result<(), PlayError>,
    ) -> Result<PlayStepResult, PlayError> {
        self.ensure_drivable()?;
        if self.session.is_some() {
            return Err(PlayError::AlreadyActive);
        }

        // Scripts run only when the project has already been built (the editor's
        // BuildScripts route writes here). If the authored world contains script
        // tables, missing or broken script output is a play-mode error; running a
        // scripted world as physics-only would make script failures look valid.
        let scripts_dir = project_root.join(SCRIPTS_DIR);
        // C# (managed) scripting is available when the built assembly's CoreCLR
        // runtimeconfig is present; it gates the managed host, field map, and C#
        // attach below.
        let want_scripts = scripts_dir.is_dir() && scripts_dir_has_runtime_config(&scripts_dir);
        // Native Rust scripts are linked into this executable or supplied by the
        // project's declared native plugins. Both paths need no C# build.
        // Either language keeps the authored per-node script
        // tables through canonicalization (so they become the runtime's pending
        // script fields) and makes an authored-scripts world legal to enter: a
        // Rust-only scripted world must not be rejected as "unbuilt C#" (S9).
        let want_native_scripts = Self::project_has_native_scripts(project_root);
        let keep_scripts = want_scripts || want_native_scripts;
        let field_map = if want_scripts {
            Some(load_named_field_map(&scripts_dir).map_err(|err| {
                PlayError::backend(format!(
                    "compiled script metadata in {} is invalid: {err}",
                    scripts_dir.display()
                ))
            })?)
        } else {
            None
        };
        // An instance pulls in its source's own script tables, so this question
        // is only answerable on the expanded world -- and expansion has to go
        // through the project's import registry, the same resolver the real load
        // below uses, because an `instance` may name an imported subasset
        // (`Model.fbx#node.acacia`) that is a registry reference, not a file. A
        // world carrying no instance is already its own expansion.
        let authored_scripts = if node_file.nodes.iter().any(|node| node.instance.is_some()) {
            world_node::expand_project_instances(node_file, field_map.as_ref(), project_root)?
                .0
                .nodes
                .iter()
                .any(|node| !node.scripts.is_empty())
        } else {
            node_file.nodes.iter().any(|node| !node.scripts.is_empty())
        };
        if authored_scripts && !keep_scripts {
            return Err(PlayError::backend(format!(
                "world contains authored scripts but compiled scripts are not available at {}; run Build Scripts before entering play",
                scripts_dir.display()
            )));
        }

        let (session_app, player) = self.build_session_app(want_scripts, project_root)?;
        let mut app = OwnedApp::new(session_app);
        // A world scripted only in Rust runs on the plain app (there is no C#
        // host to build a scripting app around), but its scripts read the same
        // `InputResource` the managed ones do and the editor's input channel
        // writes into that resource. Without it every injected key is refused
        // and Rust scripts can never see input at all.
        #[cfg(feature = "editor-package-acacia-input")]
        if want_native_scripts && !want_scripts {
            input::install_input_resource(&mut app);
        }
        let mut scripts_loaded = false;
        let preparation = (|| {
            if let Some(field_map) = field_map {
                app.world.insert_resource(field_map);
            }
            let discovered_user_paths;
            let user_paths = match self.user_paths.as_ref() {
                Some(paths) => paths,
                None => {
                    discovered_user_paths = AcaciaPaths::discover().map_err(|error| {
                        PlayError::backend(format!(
                            "failed to resolve editor-play native payload paths: {error}"
                        ))
                    })?;
                    &discovered_user_paths
                }
            };
            // Stage first, then publish where it landed: the managed side reads
            // these paths the moment scripts start, and a path pointing at a
            // directory that has not been written yet is worse than no path.
            project_config::stage_native_payload(project_root, user_paths)?;
            let native_payload =
                install_editor_play_native_payload_paths(project_root, Some(user_paths)).map_err(
                    |error| {
                        PlayError::backend(format!(
                            "failed to resolve editor-play native payload paths: {error}"
                        ))
                    },
                )?;
            if app
                .world
                .get_resource::<acacia_loader::AssetServer>()
                .is_none()
            {
                app.add_plugin(acacia_loader::AssetLoaderPlugin);
            }
            // A presenting session already runs the player's own packages.
            if player.is_none() {
                Self::apply_project_engine_packages(&mut app, project_root)?;
            }
            project_config::mount_project_imports(&mut app, project_root)?;

            // Apply the project's authored settings before the world loads, exactly as
            // a real `acacia run` does in `boot_project`: the authored-settings loader runs each
            // registered provider's `apply_to_world`, so pressing Play after editing
            // `settings/project/*.acaciadata` picks the edits up at play start. This
            // publishes registered tags, separate render and physics layer names,
            // collision presets, input action maps, and physics configuration.
            acacia_app::load_all_authored_settings(&mut app.world, project_root);
            // Play is the development host, so a `<video src="...">` naming a
            // file the project has not imported yet resolves -- inside the
            // project directory and nowhere else. A shipped player approves no
            // root and reads none of them; see `acacia_video::filesystem`.
            #[cfg(feature = "editor-package-acacia-video")]
            if let Some(video) = app.world.get_resource_mut::<acacia_video::VideoState>() {
                video.allow_filesystem_root(project_root);
            }
            // The game's audio plays from here, as it does from the built
            // player: its output opens once the authored settings are in,
            // because the output configuration is fixed when the device opens.
            project_config::start_audio_output(&mut app, project_root)?;
            Self::configure_play_persistence(&mut app, project_root, self.user_paths.as_ref())?;
            if let Some(clock) = self.controlled_clock {
                super::clock::install(&mut app, clock, project_root)?;
            }
            // The rest of the player's own boot before its world loads: with
            // the authored settings in, the fixed step follows the project's
            // physics rate and the camera renderers merge onto the pipelines.
            if let Some(player) = player.as_ref() {
                if self.controlled_clock.is_none() {
                    project_config::configure_fixed_timestep(&mut app, project_root)?;
                }
                player.apply_renderers(&mut app).map_err(|error| {
                    PlayError::backend(format!(
                        "failed to merge the project's camera renderers: {error}"
                    ))
                })?;
            }

            // Translate the editor's authoring world (components keyed by name) into
            // the canonical descriptor-id form the runtime loader expects. Keep the
            // per-node `scripts` tables when scripting is enabled so the loader can
            // turn them into pending managed-script attachments.
            let (canonical, mut logs) = {
                let registry = app
                    .world
                    .get_resource::<NodeComponentRegistry>()
                    .ok_or_else(|| {
                        PlayError::backend("node component registry is not registered")
                    })?;
                let field_map = app.world.get_resource::<FieldMapResource>();
                world_node::canonicalize_file(
                    node_file,
                    &registry,
                    field_map.as_deref(),
                    keep_scripts,
                    project_root,
                )?
            };

            let load = load_node_file_into_world(&mut app.world, &canonical)
                .map_err(|err| PlayError::backend(format!("world load failed: {err}")))?;
            ui_bridge::hydrate_documents_from_project(&mut app.world, project_root).map_err(
                |error| {
                    PlayError::backend(format!(
                        "failed to hydrate UI documents from the import manifest: {error}"
                    ))
                },
            )?;
            install(&mut app)?;

            // The game sees the Game View as its window. The player's own
            // assembly already reports the screen it was built for.
            if player.is_none() {
                app.add_plugin(acacia_runtime::OffscreenScreenPlugin(self.game_screen()));
            }
            #[cfg(feature = "editor-package-acacia-rendering")]
            if let Some(present) = self.present.as_ref() {
                super::present::open(&mut app.world, present, &mut self.frame_slots)?;
            }

            let entity_count = load.all_entities.len();
            logs.push(PlayLog::info(format!(
                "Entered play mode: loaded {entity_count} entit{}.",
                if entity_count == 1 { "y" } else { "ies" }
            )));

            // Load the project's native C-ABI plugins and wire any Rust scripts
            // they carry - the same registration + wiring the standalone runtime
            // boot performs, run here on the already-loaded play world and before
            // the managed C# attach (native attach is single-owner over the
            // authored pending-script fields). A missing dev dylib is a fatal,
            // actionable error routed through `finish_failed_enter` below, so the
            // editor process survives.
            for name in Self::load_native_play_plugins(&mut app, project_root)? {
                logs.push(PlayLog::info(format!(
                    "Loaded native plugin '{name}' for play."
                )));
            }

            let scripting = if want_scripts {
                app.begin_managed_setup();
                match Self::setup_scripting(&mut app, &scripts_dir) {
                    Ok(Some(state)) => {
                        app.complete_managed_setup(true);
                        scripts_loaded = true;
                        logs.push(PlayLog::info("Loaded C# scripts for play."));
                        Some(state)
                    }
                    Ok(None) => {
                        app.complete_managed_setup(false);
                        return Err(PlayError::backend(format!(
                            "world contains authored scripts but no managed assembly was loaded from {}",
                            scripts_dir.display()
                        )));
                    }
                    Err(err) => {
                        app.fail_managed_setup();
                        return Err(PlayError::backend(format!("C# scripts not loaded: {err}")));
                    }
                }
            } else {
                None
            };

            Ok::<_, PlayError>((load, logs, scripting, native_payload))
        })();

        // A preparation that failed drops the payload guard here, so a session
        // that never started does not leave the process answering with a
        // directory it staged for a world that is already gone.
        let (load, mut logs, scripting, native_payload) = match preparation {
            Ok(preparation) => preparation,
            Err(error) => {
                return Err(self.finish_failed_enter(app, scripts_loaded, error));
            }
        };

        self.session = Some(PlaySession {
            app,
            node_id: load.node_id,
            node_name: load.node_name,
            entities: load.all_entities,
            #[cfg(feature = "editor-package-acacia-input")]
            pending_input: input::PendingInput::default(),
            frame: 0,
            scripting,
            sent_world: Default::default(),
            _native_payload: native_payload,
        });

        // Surface any C# logs emitted during attach (Awake/OnEnable run there).
        if let Some(session) = self.session.as_mut() {
            logs.extend(logs::drain_session_logs(session));
        }
        Ok(PlayStepResult { frame: 0, logs })
    }
}

impl PlayModeBackend for RuntimePlayBackend {
    fn set_viewport(&mut self, requested: PlayViewport) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        self.viewport = PlayViewport {
            width: requested.width.max(1),
            height: requested.height.max(1),
            ..requested
        };
        self.sync_game_screen();
        Ok(())
    }

    fn set_present(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        #[cfg(not(feature = "editor-package-acacia-rendering"))]
        {
            let _ = present;
            Err(PlayError::backend(
                "this play backend was built without rendering, so it cannot present frames",
            ))
        }

        #[cfg(feature = "editor-package-acacia-rendering")]
        {
            self.present_into(present)
        }
    }

    fn share_frame_slots(&mut self, slots: SharedFrameSlots) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        #[cfg(not(feature = "editor-package-acacia-rendering"))]
        {
            let _ = slots;
            Err(PlayError::FramesNotShared(
                "this play backend was built without rendering, so it draws no frames to share"
                    .to_string(),
            ))
        }

        #[cfg(feature = "editor-package-acacia-rendering")]
        {
            self.frame_slots = Some(slots);
            Ok(())
        }
    }

    fn enter(
        &mut self,
        node_file: &NodeFile,
        project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        self.enter_with(node_file, project_root, |_| Ok(()))
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        self.ensure_drivable()?;
        let controlled_clock = self.controlled_clock;
        for _ in 0..frames {
            let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
            if let Some(clock) = controlled_clock {
                super::clock::advance(&mut session.app, clock);
            }
            input::apply_pending_input(session)?;
            // Stamp the frame number so captured logs carry it, then tick.
            if session.scripting.is_some() {
                set_current_frame(session.frame + 1);
            }
            let frame_no = session.frame + 1;
            #[cfg(feature = "project-tests")]
            super::testing::prepare_frame(&mut session.app.world, frame_no);
            // Guard the tick: a panicking script must not abort the editor.
            let outcome = session.app.update_guarded();
            #[cfg(feature = "project-tests")]
            super::testing::capture_logs(&mut session.app.world);
            if let Err(panic) = outcome {
                return Err(self.end_panicked_session(format!(
                    "script panic on frame {frame_no}: {}",
                    panic.message
                )));
            }
            session.frame += 1;
        }
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        // The editor shows the frame the last tick drew.
        #[cfg(feature = "editor-package-acacia-rendering")]
        if frames > 0 {
            super::present::present_frame(&mut session.app.world)?;
        }
        let logs = logs::drain_session_logs(session);
        Ok(PlayStepResult {
            frame: session.frame,
            logs,
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.present = None;
        self.frame_slots = None;
        if self.cleanup_pending.is_some() {
            return self.retry_pending_cleanup();
        }
        let Some(mut session) = self.session.take() else {
            return Ok(());
        };
        let scripts_loaded = session.scripting.is_some();
        if let Err(error) = session.app.finish() {
            return Err(self.handle_finish_failure(
                session.app,
                scripts_loaded,
                "play session exit failed".to_string(),
                error,
            ));
        }
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_ref().ok_or(PlayError::NotActive)?;
        live_world::snapshot(session)
    }

    fn snapshot_since(&mut self, query: PlayWorldQuery) -> Result<PlayWorldDiff, PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        live_world::diff(session, query)
    }

    #[cfg(feature = "editor-package-acacia-rendering")]
    fn camera_status(&self) -> Option<String> {
        let session = self.session.as_ref()?;
        let screen = self.game_screen();
        Some(super::camera_status::describe(
            &session.app.world,
            screen.width,
            screen.height,
        ))
    }

    #[cfg(feature = "editor-package-acacia-window")]
    fn cursor(&self) -> acacia_editor_play::PlayCursor {
        self.session
            .as_ref()
            .map_or_else(acacia_editor_play::PlayCursor::default, |session| {
                super::cursor::requested(&session.app.world)
            })
    }

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUiCanvasSnapshot>, PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_ref().ok_or(PlayError::NotActive)?;
        ui_bridge::canvas_snapshots(session)
    }

    fn input_state(&self) -> Result<PlayInputState, PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_ref().ok_or(PlayError::NotActive)?;
        input::debug_state(session)
    }

    fn apply_node(&mut self, node: &NodeData, edit: &LiveNodeEdit) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        let had_managed_runtime = session.scripting.is_some();
        let result = world_node::apply_to_live_world(&mut session.app.world, node, edit);
        let managed_runtime_was_terminated = result.is_err()
            && had_managed_runtime
            && !acacia_runtime::managed_play_is_loaded(&session.app.world);
        if managed_runtime_was_terminated {
            self.session = None;
        }
        result
    }

    fn reload_scripts(&mut self, _project_root: &Path) -> Result<ScriptReloadResult, PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        let had_managed_runtime = session.scripting.is_some();
        let result = script_reload::reload_scripts(session);
        let managed_runtime_was_terminated = result.is_err()
            && had_managed_runtime
            && !acacia_runtime::managed_play_is_loaded(&session.app.world);
        if managed_runtime_was_terminated {
            self.session = None;
        }
        result
    }

    fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        script_command::send(session, script, field, value)
    }

    fn send_input(&mut self, play_input: PlayInput) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        match play_input {
            PlayInput::Keys(keys) => input::queue_keyboard_held(session, &keys),
            PlayInput::Text(text) => input::queue_keyboard_text(session, &text),
            PlayInput::Pointer { x, y, buttons } => {
                input::queue_pointer_held(session, x, y, &buttons)
            }
            PlayInput::Scroll { x, y } => input::queue_scroll(session, [x, y]),
            PlayInput::Gamepad {
                pad,
                control,
                value,
            } => input::queue_gamepad(session, pad, &control, value),
            // A session without a window holds no cursor to free.
            PlayInput::FreeCursor => {
                #[cfg(feature = "editor-package-acacia-window")]
                super::cursor::free(&mut session.app.world);
                Ok(())
            }
        }
    }

    fn render_frame(
        &mut self,
        node_file: &NodeFile,
        project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, PlayError> {
        self.ensure_drivable()?;
        // A session that presents answers with the frame it drew last, which
        // is the frame the Game View shows.
        #[cfg(feature = "editor-package-acacia-rendering")]
        if let Some(session) = self.session.as_ref() {
            if let Some(frame) =
                super::present::save_presented_frame(&session.app.world, width, height, output)?
            {
                return Ok(frame);
            }
        }
        offscreen_render::render_frame(node_file, project_root, width, height, output)
    }

    fn bake_navmesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, PlayError> {
        navmesh::bake(vertices, indices, params)
    }

    /// The player settings' target frame rate. A rate that is not positive
    /// leaves the pace to the loop, as it leaves it to vsync in the player.
    fn target_frame_rate(&self) -> Option<u32> {
        let session = self.session.as_ref()?;
        let config = session
            .app
            .world
            .get_resource::<acacia_app::PlayerConfig>()?;
        u32::try_from(config.target_frame_rate)
            .ok()
            .filter(|rate| *rate > 0)
    }

    fn is_active(&self) -> bool {
        self.session.is_some() || self.cleanup_pending.is_some()
    }

    fn scripts_loaded(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.scripting.is_some())
            || self
                .cleanup_pending
                .as_ref()
                .is_some_and(|pending| pending.scripts_loaded)
    }
}

/// True when `dir` contains a CoreCLR `*.runtimeconfig.json`, i.e. a built
/// managed script assembly is present to load.
pub(super) fn scripts_dir_has_runtime_config(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries.flatten().any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.ends_with(".runtimeconfig.json"))
            })
        })
        .unwrap_or(false)
}

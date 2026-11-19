use std::path::Path;

use acacia_editor_play::{PlayError, PlayLog, PlaySessionId, PlayStepResult};
use acacia_node::{NodeComponentRegistry, NodeFile, load_node_file_into_world};
use acacia_paths::AcaciaPaths;
use acacia_runtime::PlayerComposition;
use acacia_scripting_core::field_map::{FieldMapResource, load_named_field_map};
use acacia_scripting_ffi::ffi::application::install_editor_play_native_payload_paths;

use super::project_config::scripts_dir_has_runtime_config;
use super::{
    OwnedApp, PlaySession, RuntimePlayBackend, SCRIPTS_DIR, input, logs, project_config, ui_bridge,
    world_node,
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
        let mut app = acacia_app::App::new();
        app.add_plugins(acacia_app::MinimalPlugins);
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
            // Only whether any script survives matters here, not its keys.
            world_node::expand_project_instances(
                node_file,
                field_map.as_ref(),
                &acacia_scripting_core::ScriptReferenceFieldRegistry::default(),
                project_root,
            )?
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
            // A presenting session already runs the player's own packages.
            if player.is_none() {
                project_config::apply_engine_packages(&mut app, project_root, self.game_screen())?;
                if want_scripts {
                    super::app_stack::install_scripting(&mut app);
                }
            }
            #[cfg(feature = "editor-package-acacia-input")]
            if app
                .world
                .get_resource::<acacia_input::InputResource>()
                .is_some()
                || (want_native_scripts && !want_scripts)
            {
                input::install_input_resource(&mut app);
            }
            project_config::mount_project_imports(&mut app, project_root)?;

            // Apply the project's authored settings before the world loads, exactly as
            // a real `acacia run` does in `boot_project`: the authored-settings loader runs each
            // registered provider's `apply_to_world`, so pressing Play after editing
            // `settings/project/*.acaciadata` picks the edits up at play start. This
            // publishes registered tags, separate render and physics layer names,
            // collision presets, input action maps, and physics configuration.
            let mut settings = acacia_app::scan_authored_settings_dir(project_root)
                .map_err(|error| PlayError::backend(format!("failed to scan settings: {error}")))?;
            // Persistence is consumed by configure_play_persistence, just as the
            // player build consumes it into runtime.bin instead of staging it.
            settings.retain(|file| {
                file.scope != acacia_app::SettingsScope::Player || file.key != "persistence"
            });
            let loaded = acacia_app::load_scoped_settings_tables(
                &mut app.world,
                settings
                    .iter()
                    .map(|file| (file.scope, file.key.clone(), file.data.clone())),
            );
            if !loaded.is_success() {
                return Err(PlayError::backend(format!(
                    "failed to load settings: {}",
                    loaded.summary()
                )));
            }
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

            // Register native metadata before scene activation, as the player
            // does, so serialized asset fields belong to the readiness closure.
            let loaded_native_plugins = Self::load_native_play_plugins(&mut app, project_root)?;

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
                let script_fields = app
                    .world
                    .get_resource::<acacia_scripting_core::ScriptReferenceFieldRegistry>()
                    .map(|script_fields| script_fields.clone())
                    .unwrap_or_default();
                world_node::canonicalize_file(
                    node_file,
                    &registry,
                    field_map.as_deref(),
                    &script_fields,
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
            for provider in &self.inspection_providers {
                provider.prepare(&mut app);
            }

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

            #[cfg(feature = "native-play")]
            {
                // Metadata is registered before readiness; callbacks run only
                // after the ready world and its presentation are prepared.
                acacia_runtime::NativeScriptHost::attach_authored(&mut app)
                    .map_err(PlayError::backend)?;
                acacia_runtime::install_pending_script_attach_pass(&mut app);
            }
            for name in loaded_native_plugins {
                logs.push(PlayLog::info(format!(
                    "Loaded native plugin '{name}' for play."
                )));
            }

            let scripting = if want_scripts {
                app.begin_managed_setup();
                match Self::setup_scripting(&mut app, &scripts_dir, &settings) {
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
            id: PlaySessionId::fresh(),
            app,
            project_root: project_root.to_path_buf(),
            node_id: load.node_id,
            node_name: load.node_name,
            entities: load.all_entities,
            #[cfg(feature = "editor-package-acacia-input")]
            pending_input: input::PendingInput::default(),
            frame: 0,
            scripting,
            sent_world: Default::default(),
            sent_input: Default::default(),
            _native_payload: native_payload,
        });

        // Surface any C# logs emitted during attach (Awake/OnEnable run there).
        if let Some(session) = self.session.as_mut() {
            logs.extend(logs::drain_session_logs(session));
        }
        Ok(PlayStepResult { frame: 0, logs })
    }
}

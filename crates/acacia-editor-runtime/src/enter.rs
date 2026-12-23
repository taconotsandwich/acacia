use acacia_app::LaunchValues;
use acacia_editor_play::{PlayError, PlayLog, PlaySessionStart, PlayStepResult};
use acacia_inspection::PlaySessionId;
use acacia_node::{NodeComponentRegistry, load_registered_node_file};
use acacia_paths::AcaciaPaths;
use acacia_runtime::{PlayerComposition, PlayerOutput};
use acacia_script_fields::field_map::{FieldMapResource, load_named_field_map};
use acacia_scripting_ffi::ffi::application::install_editor_play_native_payload_paths;

use super::play_setup::{self, PlaySetup};
use super::presenter::{self, PlayAdapter};
use super::project_config::scripts_dir_has_runtime_config;
use super::{
    OwnedApp, PlaySession, RuntimePlayBackend, launch_values, logs, play_ui, project_config, session_extension,
    world_node,
};

impl RuntimePlayBackend {
    /// Build `app` for the session `start` asks for, with its launch values in
    /// the world before the first plugin is added, as in the player, and say
    /// whether the session plays headless.
    fn build_session_app(
        &self,
        app: &mut acacia_app::App,
        managed: bool,
        start: &PlaySessionStart<'_>,
    ) -> Result<(Option<PlayerComposition>, bool), PlayError> {
        let values = launch_values::of_session(start, std::env::vars_os())?;
        let headless = self.plays_headless(&values)?;
        app.add_resource(values);
        if headless {
            let player = presenter::build_headless_app(app, start.project_root, managed, self.linked_packages)?;
            return Ok((Some(player), true));
        }
        if let Some(presenter) = presenter::linked()
            && let Some(adapter) = self.player_adapter()
        {
            let screen = self.game_screen();
            let player = presenter::build_player_app(app, presenter, start.project_root, managed, screen, adapter)?;
            return Ok((Some(player), false));
        }
        app.add_plugins(acacia_app::MinimalPlugins);
        Ok((None, false))
    }

    /// Whether a session started with `values` plays a client without a view,
    /// by the player's own rule. A server has no view to choose, whatever its
    /// values say, and a project test has the one its host names.
    fn plays_headless(&self, values: &LaunchValues) -> Result<bool, PlayError> {
        if self.role.is_server() {
            return Ok(false);
        }
        #[cfg(feature = "project-tests")]
        if self.test_host.is_some() {
            return Ok(false);
        }
        acacia_runtime::player_output(values)
            .map(|output| output == PlayerOutput::Headless)
            .map_err(|error| PlayError::backend(error.to_string()))
    }

    /// The adapter of a session that draws the game through the player's
    /// own assembly: one presenting into the Game View, or a project test
    /// that captures offscreen.
    fn player_adapter(&self) -> Option<PlayAdapter> {
        if self.present.is_some() {
            return Some(PlayAdapter::Editor);
        }
        #[cfg(feature = "project-tests")]
        if self.test_offscreen {
            return self.test_adapter();
        }
        None
    }

    /// The adapter a session's headless app opens a device on.
    fn session_adapter(&self) -> PlayAdapter {
        #[cfg(feature = "project-tests")]
        if let Some(adapter) = self.test_adapter() {
            return adapter;
        }
        PlayAdapter::Project
    }

    /// The adapter a project test asks for.
    #[cfg(feature = "project-tests")]
    fn test_adapter(&self) -> Option<PlayAdapter> {
        self.test_host.as_ref()?;
        Some(super::testing::play_adapter(self.test_gpu_adapter))
    }

    pub(super) fn enter_with(
        &mut self,
        start: PlaySessionStart<'_>,
        install: impl FnOnce(&mut acacia_app::App) -> Result<(), PlayError>,
    ) -> Result<PlayStepResult, PlayError> {
        self.ensure_drivable()?;
        if self.session.is_some() {
            return Err(PlayError::AlreadyActive);
        }
        let PlaySessionStart {
            world: node_file,
            project_root,
            ..
        } = start;

        // Scripts run only when the project has already been built (the editor's
        // BuildScripts route writes here). If the authored world contains script
        // tables, missing or broken script output is a play-mode error; running a
        // scripted world as physics-only would make script failures look valid.
        let scripts_dir = project_config::scripts_dir(project_root, self.role);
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
        let want_native_scripts = Self::project_has_native_scripts(project_root, self.role);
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
                &acacia_script_fields::ScriptReferenceFieldRegistry::default(),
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
                "world contains authored scripts but compiled scripts are not available for the {} at {}; run Build Scripts before entering play",
                self.role.as_str(),
                scripts_dir.display()
            )));
        }

        let mut app = OwnedApp::new(acacia_app::App::new());
        let (player, headless) = match self.build_session_app(&mut app, want_scripts, &start) {
            Ok(built) => built,
            Err(error) => return Err(self.finish_failed_enter(app, false, error)),
        };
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
                        PlayError::backend(format!("failed to resolve editor-play native payload paths: {error}"))
                    })?;
                    &discovered_user_paths
                }
            };
            // Stage first, then publish where it landed: the managed side reads
            // these paths the moment scripts start, and a path pointing at a
            // directory that has not been written yet is worse than no path.
            project_config::stage_native_payload(project_root, user_paths)?;
            let native_payload =
                install_editor_play_native_payload_paths(project_root, Some(user_paths)).map_err(|error| {
                    PlayError::backend(format!("failed to resolve editor-play native payload paths: {error}"))
                })?;
            // The player's own assembly already runs the project's packages.
            if player.is_none() {
                project_config::apply_engine_packages(
                    &mut app,
                    project_root,
                    self.game_screen(),
                    self.session_adapter(),
                    self.role,
                    self.linked_packages,
                )?;
                if want_scripts {
                    super::app_stack::install_scripting(&mut app, true);
                }
            }
            // Scripted sessions installed their packages with the scripting
            // runtime; native scripts alone ask for them here, unless the game
            // runs without the devices they would open.
            session_extension::install(&mut app, want_native_scripts && !want_scripts && !headless);
            // A game without a picture has no use for the project's shaders.
            let presenter = presenter::linked().filter(|_| !headless);
            project_config::mount_project_imports(&mut app, project_root, presenter)?;

            // Apply the project's authored settings before the world loads, exactly as
            // a real `acacia run` does in `boot_project`: the authored-settings loader runs each
            // registered provider's `apply_to_world`, so pressing Play after editing
            // `settings/project/*.acaciadata` picks the edits up at play start. This
            // publishes registered tags, separate render and physics layer names,
            // collision presets, input action maps, and physics configuration.
            let mut settings = acacia_app::scan_authored_settings_dir(project_root)
                .map_err(|error| PlayError::backend(format!("failed to scan settings: {error}")))?;
            // Persistence is consumed by the persistence package's play setup,
            // just as the player build consumes it into runtime.bin instead of
            // staging it. The testing settings are the test runner's alone, and
            // the build does not stage them either.
            settings.retain(|file| {
                !matches!(
                    (file.scope, file.key.as_str()),
                    (acacia_app::SettingsScope::Player, "persistence")
                        | (acacia_app::SettingsScope::Project, "testing")
                )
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
            // The packages start here, as they do in the built player: the
            // game's audio output opens once the authored settings are in,
            // because the output configuration is fixed when the device opens.
            // A headless player opens no output.
            if !headless {
                project_config::start_packages(&mut app, project_root, self.role)?;
            }
            play_setup::run(
                &mut app,
                &PlaySetup {
                    project_root,
                    user_paths: self.user_paths.as_ref(),
                },
            )?;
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
                    PlayError::backend(format!("failed to merge the project's camera renderers: {error}"))
                })?;
            }

            // Register native metadata before scene activation, as the player
            // does, so serialized asset fields belong to the readiness closure.
            let loaded_native_plugins = Self::load_native_play_plugins(&mut app, project_root, self.role)?;

            // The game sees the Game View as its window, and a dedicated
            // server has none. The player's own assembly already reports the
            // screen it was built for.
            if !self.role.is_server() {
                let title = project_config::project_name(project_root)?;
                match player.as_ref() {
                    Some(player) => player.apply_window_settings(&mut app, &title),
                    None => {
                        app.add_plugin(acacia_runtime::OffscreenScreenPlugin(self.game_screen()));
                        acacia_runtime::apply_window_settings(&mut app.world, &title);
                    }
                }
            }
            // The scripts load before the world, as in the player's boot: a
            // scene is checked against the script names and data asset types
            // they register.
            let scripting = if want_scripts {
                app.begin_managed_setup();
                match Self::load_scripting(&mut app, &scripts_dir, &settings) {
                    Ok(Some(state)) => {
                        app.complete_managed_setup(true);
                        scripts_loaded = true;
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

            // Translate the editor's authoring world (components keyed by name) into
            // the canonical descriptor-id form the runtime loader expects. Keep the
            // per-node `scripts` tables when scripting is enabled so the loader can
            // turn them into pending managed-script attachments.
            let (canonical, mut logs) = {
                let registry = app
                    .world
                    .get_resource::<NodeComponentRegistry>()
                    .ok_or_else(|| PlayError::backend("node component registry is not registered"))?;
                let field_map = app.world.get_resource::<FieldMapResource>();
                let script_fields = app
                    .world
                    .get_resource::<acacia_script_fields::ScriptReferenceFieldRegistry>()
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

            // The world loads as the player's startup node does, as a loaded
            // file whose nodes carry its owner, so unloading it, or losing
            // its roots, removes it the same way. The editor hands the world
            // over in memory, so the file has no path.
            let load = load_registered_node_file(&mut app.world, "", &canonical)
                .map_err(|err| PlayError::backend(format!("world load failed: {err}")))?;
            play_ui::hydrate_documents(&mut app.world, project_root)?;
            install(&mut app)?;
            app.add_plugin(acacia_inspection::profiler_provider::ProfilerInspectionPlugin);
            let session_inspection = super::host_inspection::session_registry(&self.host_inspection, &app.world);
            session_inspection.prepare(&mut app);

            if let (Some(present), Some(presenter)) = (self.present.as_ref(), presenter) {
                presenter.open(&mut app.world, present, &mut self.frame_slots)?;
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
                    .map_err(|error| PlayError::backend(error.to_string()))?;
                acacia_runtime::install_pending_script_attach_pass(&mut app);
            }
            for name in loaded_native_plugins {
                logs.push(PlayLog::info(format!("Loaded native plugin '{name}' for play.")));
            }

            // `Awake` and `OnEnable` run here, over the ready world.
            if scripting.is_some() {
                acacia_runtime::attach_managed_play(&mut app)
                    .map_err(|err| PlayError::backend(format!("C# scripts not loaded: {err}")))?;
                logs.push(PlayLog::info("Loaded C# scripts for play."));
            }

            Ok::<_, PlayError>((load, logs, scripting, native_payload, session_inspection))
        })();

        // A preparation that failed drops the payload guard here, so a session
        // that never started does not leave the process answering with a
        // directory it staged for a world that is already gone.
        let (load, mut logs, scripting, native_payload, session_inspection) = match preparation {
            Ok(preparation) => preparation,
            Err(error) => {
                return Err(self.finish_failed_enter(app, scripts_loaded, error));
            }
        };

        self.session = Some(PlaySession {
            id: PlaySessionId::fresh(),
            app,
            headless,
            project_root: project_root.to_path_buf(),
            node_id: load.node_id,
            node_name: load.node_name,
            entities: load.all_entities,
            domains: Vec::new(),
            inspection: session_inspection,
            frame: 0,
            scripting,
            sent_world: Default::default(),
            sent_input: Default::default(),
            _native_payload: native_payload,
        });

        // Surface any C# logs emitted during attach (Awake/OnEnable run there),
        // and the imported assets the load found that do not decode.
        let session = self.session.as_mut().expect("the session started above");
        logs.extend(logs::drain_session_logs(session));
        Ok(PlayStepResult {
            frame: 0,
            logs,
            failed_loads: super::failed_loads::take(&mut session.app.world),
            published_values: launch_values::take_published(&mut session.app.world),
        })
    }
}

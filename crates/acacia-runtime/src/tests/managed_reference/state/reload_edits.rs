//! Reloads of scripts and libraries that were built again in between.

use std::path::Path;

use super::waiting_scripts::author;
use super::*;
use acacia_app::App;
use acacia_binary::{Table, Value};
use acacia_core::Entity;
use acacia_script_cs::hosting::abi::ManagedHostKind;
use acacia_script_fields::managed_script_fields::ManagedScriptFieldReaders;

use crate::managed_scripts::test_support::{enter_managed_play_test, start_managed_play};
use crate::{ManagedPlayError, ManagedPlayReloadError};

const EDITED: &str = "ScriptTestAssembly.EditedScript";
const PROBE: &str = "ScriptTestAssembly.LoadContextProbe";
/// The edit that changes only what [`EDITED`] does.
const OTHER_CODE: &str = "EDITED_SCRIPT_CODE";
/// The edit that changes only what the library does that [`EDITED`] calls.
const OTHER_LIBRARY: &str = "EDITED_LIBRARY";

const GAME_DLL: &str = "ScriptTestAssembly.dll";
const GAME_SYMBOLS: &str = "ScriptTestAssembly.pdb";

/// The folder a game's scripts are built into.
struct ScriptsDir(tempfile::TempDir);

impl ScriptsDir {
    fn new() -> Self {
        crate::retain_managed_pinvoke_exports();
        let built = build_managed_reference_scripts().path();
        // The first game to run gives the process its engine assembly, so that
        // one must be the folder that outlives this test.
        crate::shared_coreclr_host(
            &built.join("ScriptTestAssembly.runtimeconfig.json"),
            ManagedHostKind::Editor,
        )
        .expect("start CoreCLR");
        let dir = Self(tempfile::tempdir().expect("scripts folder"));
        dir.install(built, |_| true);
        dir
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    /// Put the files `built` holds and `picked` names in place.
    fn install(&self, built: &Path, picked: impl Fn(&str) -> bool) {
        for entry in std::fs::read_dir(built).expect("read built scripts") {
            let entry = entry.expect("read built scripts");
            let name = entry.file_name();
            let name = name.to_str().expect("UTF-8 file name");
            if entry.path().is_file() && picked(name) {
                self.write(name, &std::fs::read(entry.path()).expect("read built script file"));
            }
        }
    }

    /// Give the game a file with other bytes, as a new file and not over the
    /// old one, which the process may have mapped.
    fn write(&self, name: &str, bytes: &[u8]) {
        let incoming = self.path().join("incoming");
        std::fs::write(&incoming, bytes).expect("write script file");
        std::fs::rename(&incoming, self.path().join(name)).expect("install script file");
    }
}

/// A game that plays, with [`EDITED`] and [`PROBE`] on its one node.
struct Game {
    app: App,
    scripts: ScriptsDir,
    node: Entity,
}

impl Game {
    fn play() -> Self {
        let scripts = ScriptsDir::new();
        crate::package_ffi::register();
        let mut app = App::new();
        app.add_plugins(acacia_app::MinimalPlugins);
        app.add_plugin(acacia_node::NodePlugin);
        app.add_plugin(acacia_script_cs::ScriptingPlugin);
        app.add_resource(acacia_ecs::FixedTimestep::with_fixed_delta(1.0 / 60.0));
        let node = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
        author(&mut app.world, node, EDITED, "Updates", Value::Integer(0), true);
        author(&mut app.world, node, PROBE, "InMemory", Value::Integer(0), true);
        start_managed_play(&mut app, scripts.path());
        Self { app, scripts, node }
    }

    fn run_frame(&mut self) {
        let seconds = 1.0 / 60.0;
        acacia_app::engine::TimeState::of_mut(&mut self.app.world.resource_mut::<acacia_app::Time>())
            .advance_seconds_before_schedule(seconds);
        self.app.update();
    }

    fn reload(&mut self) {
        crate::reload_managed_play(&mut self.app).expect("the scripts reload");
    }

    fn fields(&self, script: &str) -> Table {
        let readers = *self.app.world.resource::<ManagedScriptFieldReaders>();
        let mut scripts = (readers.collect)(&self.app.world, self.node)
            .unwrap_or_else(|error| panic!("{}: {}", error.script, error.message));
        match scripts.remove(script) {
            Some(Value::Table(fields)) => fields,
            other => panic!("{script} has no fields: {other:?}"),
        }
    }

    /// What each Awake of [`EDITED`] ran. The symbols of the code that ran
    /// last name the line it was written on.
    fn ran(&self) -> String {
        let mut fields = self.fields(EDITED);
        assert_eq!(fields["NamesItsLine"], Value::Boolean(true));
        match fields.remove("Ran") {
            Some(Value::String(ran)) => ran,
            other => panic!("{EDITED} does not say what it ran: {other:?}"),
        }
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        if crate::managed_play_is_loaded(&self.app.world) {
            let _ = crate::teardown_managed_play(&mut self.app.world);
        }
    }
}

#[test]
fn each_reload_runs_the_code_of_the_build_before_it() {
    let _managed_play_guard = enter_managed_play_test();
    let mut game = Game::play();
    assert_eq!(game.ran(), "script with library; ");

    game.scripts
        .install(stage_test_assembly(Some(OTHER_CODE)).path(), |_| true);
    game.reload();
    assert_eq!(game.ran(), "script with library; edited script with library; ");

    game.scripts.install(build_managed_reference_scripts().path(), |_| true);
    game.reload();
    assert_eq!(
        game.ran(),
        "script with library; edited script with library; script with library; "
    );
}

#[test]
fn a_reload_runs_the_code_of_a_library_built_again() {
    let _managed_play_guard = enter_managed_play_test();
    let mut game = Game::play();

    game.scripts
        .install(stage_test_assembly(Some(OTHER_LIBRARY)).path(), |name| {
            name.starts_with("ScriptPackageAssembly.")
        });
    game.reload();

    assert_eq!(game.ran(), "script with library; script with edited library; ");
}

/// A reload can read the files while a build writes them.
#[test]
fn a_reload_that_finds_half_a_build_leaves_the_old_code_running() {
    let _managed_play_guard = enter_managed_play_test();
    let mut game = Game::play();
    let edited = stage_test_assembly(Some(OTHER_CODE));
    let dll = std::fs::read(edited.path().join(GAME_DLL)).unwrap();
    let symbols = std::fs::read(edited.path().join(GAME_SYMBOLS)).unwrap();

    for half_built in [&dll[..], &dll[..dll.len() / 2]] {
        game.scripts.write(GAME_DLL, half_built);
        let updates = game.fields(EDITED)["Updates"].clone();

        let error = crate::reload_managed_play(&mut game.app).expect_err("half a build");

        assert!(
            matches!(
                error,
                ManagedPlayError::ReloadStage(ManagedPlayReloadError::PrepareFailed(_))
            ),
            "{error}"
        );
        assert!(crate::managed_play_is_loaded(&game.app.world));
        game.run_frame();
        assert_eq!(game.ran(), "script with library; ", "no script starts over");
        let Value::Integer(updates) = updates else {
            panic!("{updates:?}");
        };
        assert_eq!(game.fields(EDITED)["Updates"], Value::Integer(updates + 1));
    }

    game.scripts.write(GAME_DLL, &dll);
    game.scripts.write(GAME_SYMBOLS, &symbols);
    game.reload();
    assert_eq!(game.ran(), "script with library; edited script with library; ");
}

#[test]
fn a_reload_frees_the_code_it_replaces() {
    let _managed_play_guard = enter_managed_play_test();
    let mut game = Game::play();

    for _ in 0..3 {
        game.reload();
        game.run_frame();
    }

    assert_eq!(game.fields(PROBE)["InMemory"], Value::Integer(1));
}

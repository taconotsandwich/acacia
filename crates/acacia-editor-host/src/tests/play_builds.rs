use super::*;
use acacia_project::{manifest::ProjectManifest, native_plugins::play_image::ProjectPlayImage};

#[test]
fn prompt_preserves_the_reason_for_an_image_built_by_another_engine() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().canonicalize().unwrap();
    let plugin = project.join("plugin");
    let api = project.join("script-api");
    let engine = project.join("engine");
    for directory in [
        plugin.join("src"),
        api.join("src"),
        api.join("script-rs/src"),
        engine.clone(),
    ] {
        std::fs::create_dir_all(directory).unwrap();
    }
    std::fs::write(project.join("acacia.toml"), "[project]\nname = \"prompt-test\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\nsample = { path = \"plugin\", importers = false }\n").unwrap();
    std::fs::write(plugin.join("Cargo.toml"), "[package]\nname = \"sample-plugin\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[lib]\ncrate-type = [\"rlib\"]\n[dependencies]\nacacia = { path = \"../script-api\", features = [\"script\"] }\n").unwrap();
    std::fs::write(plugin.join("src/lib.rs"), "").unwrap();
    std::fs::write(
        api.join("Cargo.toml"),
        "[package]\nname = \"acacia\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
         [dependencies]\nacacia-script-rs = { path = \"script-rs\", optional = true }\n\
         [features]\nscript = [\"dep:acacia-script-rs\"]\n",
    )
    .unwrap();
    std::fs::write(api.join("src/lib.rs"), "").unwrap();
    std::fs::write(
        api.join("script-rs/Cargo.toml"),
        "[package]\nname = \"acacia-script-rs\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(api.join("script-rs/src/lib.rs"), "").unwrap();
    acacia_project::cargo_workspace::write_default(&project, &["plugin", "script-api"]).unwrap();
    let identity = |commit: char| {
        serde_json::json!({
            "version": "0.1.0", "commit": commit.to_string().repeat(40), "dirty": false
        })
    };
    std::fs::write(engine.join("engine-build.json"), identity('b').to_string()).unwrap();
    let root = acacia_paths::project_cache_dir(&project).join("play");
    let directory = root.join("images/fixture");
    std::fs::create_dir_all(&directory).unwrap();
    for name in ["project-play", "scripts.json", "editor-declarations.json"] {
        std::fs::write(directory.join(name), "{}").unwrap();
    }
    let manifest = ProjectManifest::load(&project).unwrap();
    let descriptor = serde_json::json!({
        "input_fingerprint": ProjectPlayImage::fingerprint(&manifest).unwrap(),
        "executable": directory.join("project-play"),
        "manifest": directory.join("scripts.json"),
        "editor_declarations": directory.join("editor-declarations.json"),
        "project_root": project,
        "script_crates": [plugin],
        "engine_source": {"root": engine, "identity": identity('a')}
    });
    std::fs::write(root.join("current.json"), descriptor.to_string()).unwrap();

    let check = check_play_builds(&project, BuildRoles::CLIENT);
    assert_eq!(check.pending().native_plugins, BuildRoles::CLIENT);
    let prompt = check.prompt().expect("an outdated image requires rebuilding");
    assert_eq!(prompt.title, "Rebuild Plugins");
    assert!(
        prompt.reason.contains("Native plugin 'sample-plugin'"),
        "{}",
        prompt.reason
    );
    assert!(
        prompt.reason.contains(&format!(
            "was built against engine 0.1.0 (aaaaaaaaaaaa) at {}, which is now 0.1.0 (bbbbbbbbbbbb); \
             rebuild the Play image",
            engine.display()
        )),
        "{}",
        prompt.reason
    );
    assert!(!prompt.reason.contains("not been built yet"), "{}", prompt.reason);
}

fn stale_scripts() -> ScriptBuildState {
    ScriptBuildState::Stale {
        newest_source: "/game/Player.cs".into(),
    }
}

fn stale_plugin() -> NativePluginBuildState {
    NativePluginBuildState::Stale {
        plugin: "ai".into(),
        newest_source: "/game/ai/lib.rs".into(),
    }
}

fn missing(plugin: &str) -> NativePluginBuildState {
    NativePluginBuildState::NeverBuilt { plugin: plugin.into() }
}

fn refused(plugin: &str) -> NativePluginBuildState {
    NativePluginBuildState::InvalidImage {
        plugin: plugin.into(),
        reason: "its engine moved".into(),
    }
}

fn check(states: impl IntoIterator<Item = (RuntimeRole, ScriptBuildState, NativePluginBuildState)>) -> PlayBuildCheck {
    let roles = states.into_iter().map(|(role, scripts, native_plugins)| RoleBuilds {
        role,
        scripts,
        native_plugins,
    });
    PlayBuildCheck { roles: roles.collect() }
}

/// The title and the reason `check` asks with.
fn asked(check: &PlayBuildCheck) -> Option<(&'static str, String)> {
    check.prompt().map(|prompt| (prompt.title, prompt.reason))
}

#[test]
fn a_roles_prompt_says_what_is_missing_or_old_in_its_own_words() {
    use NativePluginBuildState::{Fresh as PluginsFresh, NoPlugins};
    use ScriptBuildState::{Fresh, NeverBuilt, NoSources};
    let nothing = [
        (NoSources, NoPlugins),
        (NoSources, PluginsFresh),
        (Fresh, NoPlugins),
        (Fresh, PluginsFresh),
    ];
    for (scripts, native_plugins) in nothing {
        for role in [RuntimeRole::Client, RuntimeRole::Server] {
            let check = check([(role, scripts.clone(), native_plugins.clone())]);
            assert_eq!(check.pending(), PendingPlayBuilds::default());
            assert!(!check.pending().any());
            assert!(asked(&check).is_none());
        }
    }
    for (scripts, native_plugins, half, client, server) in [
        (
            stale_scripts(),
            PluginsFresh,
            "Scripts",
            "Player.cs changed after the last script build.",
            "Player.cs changed after the server's last script build.",
        ),
        (
            NeverBuilt,
            NoPlugins,
            "Scripts",
            "The project's script sources have not been built yet.",
            "The server's scripts have not been built yet.",
        ),
        (
            Fresh,
            stale_plugin(),
            "Plugins",
            "Lib.rs changed after the last build of native plugin 'ai'.",
            "Lib.rs changed after the server's last build of native plugin 'ai'.",
        ),
        (
            Fresh,
            missing("ai"),
            "Plugins",
            "Native plugin 'ai' has not been built yet.",
            "The server's native plugin 'ai' has not been built yet.",
        ),
        (
            Fresh,
            refused("ai"),
            "Plugins",
            "Native plugin 'ai' needs rebuilding: its engine moved.",
            "The server's native plugin 'ai' needs rebuilding: its engine moved.",
        ),
        (
            NoSources,
            missing("project-play"),
            "Plugins",
            "The project Play image has not been built.",
            "The server's Play image has not been built.",
        ),
        (
            NoSources,
            refused("project-play"),
            "Plugins",
            "The project Play image needs rebuilding: its engine moved.",
            "The server's Play image needs rebuilding: its engine moved.",
        ),
        (
            stale_scripts(),
            stale_plugin(),
            "Scripts and Plugins",
            "Player.cs changed after the last script build, and lib.rs changed after the last build of \
             native plugin 'ai'.",
            "Player.cs changed after the server's last script build, and lib.rs changed after the server's \
             last build of native plugin 'ai'.",
        ),
    ] {
        for (role, roles, title, reason) in [
            (
                RuntimeRole::Client,
                BuildRoles::CLIENT,
                format!("Rebuild {half}"),
                client,
            ),
            (
                RuntimeRole::Server,
                BuildRoles::SERVER,
                format!("Rebuild Server {half}"),
                server,
            ),
        ] {
            let of_half = |stale: bool| if stale { roles } else { BuildRoles::default() };
            let expected = PendingPlayBuilds {
                scripts: of_half(scripts.needs_rebuild()),
                native_plugins: of_half(native_plugins.needs_rebuild()),
            };
            let check = check([(role, scripts.clone(), native_plugins.clone())]);
            assert_eq!(check.pending(), expected);
            assert!(expected.any());
            let prompt = check.prompt().expect("a missing or old half is asked about");
            assert_eq!((prompt.title, prompt.reason.as_str()), (title.as_str(), reason));
        }
    }
}

#[test]
fn a_prompt_for_both_roles_names_the_server_only_where_only_it_waits() {
    use NativePluginBuildState::Fresh as PluginsFresh;
    use ScriptBuildState::{Fresh, NeverBuilt};
    let both = |client: (ScriptBuildState, NativePluginBuildState),
                server: (ScriptBuildState, NativePluginBuildState)| {
        check([
            (RuntimeRole::Client, client.0, client.1),
            (RuntimeRole::Server, server.0, server.1),
        ])
    };
    let every = both((stale_scripts(), PluginsFresh), (NeverBuilt, PluginsFresh));
    assert_eq!(every.pending().scripts, BuildRoles::BOTH);
    assert_eq!(every.pending().native_plugins, BuildRoles::default());
    let reason = "Player.cs changed after the last script build.";
    assert_eq!(asked(&every), Some(("Rebuild Scripts", reason.into())));

    let server = both((Fresh, PluginsFresh), (stale_scripts(), missing("project-play")));
    assert_eq!(server.pending().scripts, BuildRoles::SERVER);
    assert_eq!(server.pending().native_plugins, BuildRoles::SERVER);
    let reason =
        "Player.cs changed after the server's last script build, and the server's Play image has not been built.";
    assert_eq!(
        asked(&server),
        Some(("Rebuild Server Scripts and Plugins", reason.into()))
    );

    let scripts_and_server_image = both((stale_scripts(), PluginsFresh), (Fresh, missing("project-play")));
    assert_eq!(scripts_and_server_image.pending().scripts, BuildRoles::CLIENT);
    assert_eq!(scripts_and_server_image.pending().native_plugins, BuildRoles::SERVER);
    let reason = "Player.cs changed after the last script build, and the server's Play image has not been built.";
    assert_eq!(
        asked(&scripts_and_server_image),
        Some(("Rebuild Scripts and Plugins", reason.into()))
    );

    let plugins_and_server_scripts = both((Fresh, stale_plugin()), (NeverBuilt, PluginsFresh));
    let reason =
        "The server's scripts have not been built yet, and lib.rs changed after the last build of native plugin 'ai'.";
    assert_eq!(
        asked(&plugins_and_server_scripts),
        Some(("Rebuild Scripts and Plugins", reason.into()))
    );
}

#[test]
fn a_check_measures_each_role_play_starts() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(
        temp.path().join("acacia.toml"),
        "[project]\nname = \"roles\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-script-cs\"]\n",
    )
    .unwrap();
    let scripts = temp.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(scripts.join("Game.csproj"), "<Project Sdk=\"Acacia.Sdk\" />").unwrap();
    std::fs::write(scripts.join("Player.cs"), "").unwrap();
    let pending = |roles| check_play_builds(temp.path(), roles).pending();
    let waits = |scripts, native_plugins| PendingPlayBuilds {
        scripts,
        native_plugins,
    };
    assert_eq!(pending(BuildRoles::default()), PendingPlayBuilds::default());
    assert_eq!(
        pending(BuildRoles::CLIENT),
        waits(BuildRoles::CLIENT, BuildRoles::default())
    );
    assert_eq!(
        pending(BuildRoles::SERVER),
        waits(BuildRoles::SERVER, BuildRoles::SERVER)
    );
    assert_eq!(pending(BuildRoles::BOTH), waits(BuildRoles::BOTH, BuildRoles::SERVER));
}

#[test]
fn only_a_build_that_is_not_there_is_missing_and_an_old_one_waits_for_the_answer() {
    use RuntimeRole::{Client, Server};
    for (plugins, is_missing) in [
        (NativePluginBuildState::NoPlugins, false),
        (NativePluginBuildState::Fresh, false),
        (stale_plugin(), false),
        (missing("ai"), true),
        (refused("ai"), true),
    ] {
        let builds = check([(Server, ScriptBuildState::Fresh, plugins.clone())]).missing();
        assert_eq!(builds.native_plugins.server, is_missing, "{plugins:?}");
        assert_eq!(builds.any(), is_missing, "{plugins:?}");
    }
    for (scripts, is_missing) in [
        (ScriptBuildState::NoSources, false),
        (ScriptBuildState::Fresh, false),
        (stale_scripts(), false),
        (ScriptBuildState::NeverBuilt, true),
    ] {
        let builds = check([(Client, scripts.clone(), NativePluginBuildState::Fresh)]).missing();
        assert_eq!(builds.scripts.client, is_missing, "{scripts:?}");
        assert_eq!(builds.any(), is_missing, "{scripts:?}");
    }
    let each_its_own = check([
        (Client, ScriptBuildState::NeverBuilt, stale_plugin()),
        (Server, stale_scripts(), missing("ai")),
    ]);
    assert_eq!(
        each_its_own.missing(),
        PendingPlayBuilds {
            scripts: BuildRoles::CLIENT,
            native_plugins: BuildRoles::SERVER,
        }
    );
}

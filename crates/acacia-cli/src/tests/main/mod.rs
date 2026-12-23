use acacia_editor_protocol::routes::api;

use super::*;

#[cfg(feature = "build")]
mod clean;
#[cfg(feature = "build")]
mod profile_options;

#[cfg(feature = "build")]
#[test]
fn dlc_check_requires_both_catalogs_and_excludes_node_inputs() {
    assert!(Cli::try_parse_from(["acacia", "check", "--dlc", "dlc"]).is_err());
    assert!(Cli::try_parse_from(["acacia", "check", "--against", "base"]).is_err());
    let cli = Cli::try_parse_from(["acacia", "check", "--dlc", "dlc", "--against", "base"]).unwrap();
    let Commands::Check(args) = cli.command else {
        panic!("expected check")
    };
    assert_eq!(args.dlc, Some(PathBuf::from("dlc")));
    assert_eq!(args.against, Some(PathBuf::from("base")));
    assert!(Cli::try_parse_from(["acacia", "check", "world.acacia", "--dlc", "dlc", "--against", "base"]).is_err());
}

#[test]
fn minimal_cli_commands_parse_without_optional_features() {
    let new_project = Cli::try_parse_from(["acacia", "new", "my-game", "--template", "sample-3d-minimal"])
        .expect("new should remain available without optional features");
    assert!(matches!(new_project.command, Commands::New { name, template, .. }
        if name == "my-game" && template == "sample-3d-minimal"));

    let merge = Cli::try_parse_from(["acacia", "internal", "merge-driver", "base", "ours", "theirs"])
        .expect("merge-driver should remain available without optional features");
    assert!(matches!(
        merge.command,
        Commands::Internal {
            action: InternalAction::MergeDriver { .. }
        }
    ));

    let validate = Cli::try_parse_from(["acacia", "check", "world.acacia"])
        .expect("check should remain available without optional features");
    assert!(matches!(validate.command, Commands::Check(_)));

    let packages =
        Cli::try_parse_from(["acacia", "pkg", "list"]).expect("pkg should remain available without optional features");
    assert!(matches!(
        packages.command,
        Commands::Pkg {
            action: PkgAction::List { .. }
        }
    ));
}

#[test]
fn a_worker_job_goes_with_any_command_and_no_help_names_it() {
    let cli = Cli::try_parse_from([
        "acacia",
        "--worker-job",
        "session:4",
        "internal",
        "route",
        "Acacia.Project.Check",
        "--project",
        "game",
    ])
    .unwrap();
    assert_eq!(cli.worker_job.as_deref(), Some("session:4"));
    assert!(matches!(
        cli.command,
        Commands::Internal { action: InternalAction::Route { api, project } }
            if api == "Acacia.Project.Check" && project == std::path::Path::new("game")
    ));
    let cli = Cli::try_parse_from(["acacia", "check", "--worker-job", "session:4"]).unwrap();
    assert_eq!(cli.worker_job.as_deref(), Some("session:4"));
    assert_eq!(Cli::try_parse_from(["acacia", "check"]).unwrap().worker_job, None);
    let help = <Cli as clap::CommandFactory>::command().render_long_help().to_string();
    assert!(!help.contains("worker-job"), "{help}");
}

#[test]
fn package_override_path_subcommand_parses() {
    let cli = Cli::try_parse_from(["acacia", "pkg", "override-path", "--create"])
        .expect("package override path should parse");
    assert!(matches!(
        cli.command,
        Commands::Pkg {
            action: PkgAction::OverridePath { create: true, .. }
        }
    ));
}

#[cfg(feature = "lighting")]
#[test]
fn bake_lighting_runs_under_build_with_its_scene_project_and_profile() {
    use std::path::Path;

    let cli = Cli::try_parse_from(["acacia", "build", "lighting", "--scene", "room.acacia"])
        .expect("build lighting should parse");
    let Commands::Build {
        action: Some(BuildAction::Lighting {
            scene,
            project,
            profile,
        }),
        ..
    } = cli.command
    else {
        panic!("expected build lighting");
    };
    assert_eq!(scene, Path::new("room.acacia"));
    assert_eq!(project, Path::new("."));
    assert_eq!(profile, None);

    let cli = Cli::try_parse_from([
        "acacia",
        "build",
        "lighting",
        "--scene",
        "room.acacia",
        "--project",
        "game",
        "--profile",
        "fast.acaciadata",
    ])
    .expect("build lighting should parse its options");
    let Commands::Build {
        action: Some(BuildAction::Lighting { project, profile, .. }),
        ..
    } = cli.command
    else {
        panic!("expected build lighting");
    };
    assert_eq!(project, Path::new("game"));
    assert_eq!(profile.as_deref(), Some(Path::new("fast.acaciadata")));

    for refused in [
        &["acacia", "bake-lighting", "room.acacia"][..],
        &["acacia", "build", "lighting"],
        &[
            "acacia",
            "build",
            "--profile",
            "dev",
            "lighting",
            "--scene",
            "room.acacia",
        ],
    ] {
        assert!(Cli::try_parse_from(refused).is_err(), "{refused:?}");
    }

    let cli = Cli::try_parse_from(["acacia", "build", "--profile", "dev"]).expect("a plain build still parses");
    assert!(matches!(cli.command, Commands::Build { action: None, .. }));
}

/// The game flags `acacia run` reads from `args`.
#[cfg(feature = "run")]
fn game(args: &[&str]) -> Result<GameArgs, clap::Error> {
    match Cli::try_parse_from([&["acacia", "run"], args].concat())?.command {
        Commands::Run { call, game, .. } => {
            assert!(!call.is_given(), "{args:?} run a route");
            Ok(game)
        }
        _ => panic!("{args:?} are not a run"),
    }
}

#[cfg(feature = "run")]
#[test]
fn run_watches_on_request_and_never_during_a_smoke_run() {
    assert!(game(&["--watch"]).unwrap().watch);
    assert!(!game(&[]).unwrap().watch);
    assert!(game(&["--watch", "--smoke-seconds", "1"]).is_err());
}

#[cfg(feature = "run")]
#[test]
fn a_plan_run_takes_no_flag_that_the_plan_decides() {
    for flag in [
        &["--target", "linux"][..],
        &["--role", "client"],
        &["--web-port", "0"],
        &["--no-open"],
        &["--inspect=127.0.0.1:0"],
    ] {
        let error = game(&[&["--plan", "versus"], flag].concat()).err().unwrap();
        assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict, "{flag:?}");
    }
    assert!(game(&["--plan", "versus", "--watch"]).unwrap().watch);
}

#[cfg(feature = "run")]
#[test]
fn a_run_passes_its_flags_on_as_the_arguments_of_the_route() {
    let arguments = |args: &[&str]| serde_json::to_value(RunArguments::from(game(args).unwrap())).unwrap();
    assert_eq!(
        arguments(&["--plan", "versus", "--profile", "release", "--smoke-seconds", "3"]),
        serde_json::json!({
            "profile": "release", "target": null, "role": null, "smokeSeconds": 3,
            "webPort": null, "noOpen": null, "inspect": null, "plan": "versus",
        })
    );
    assert_eq!(
        arguments(&["--no-open"]),
        serde_json::json!({
            "profile": "dev", "target": null, "role": "client", "smokeSeconds": null,
            "webPort": null, "noOpen": true, "inspect": null, "plan": null,
        })
    );
}

#[cfg(feature = "run")]
#[test]
fn run_parses_optional_inspect_address() {
    let args = game(&["--inspect", "--target", "web"]).unwrap();
    assert_eq!(args.inspect.as_deref(), Some("127.0.0.1:0"));
    assert_eq!(args.target.as_deref(), Some("web"));
    let args = game(&["--inspect", "127.0.0.1:9100"]).unwrap();
    assert_eq!(args.inspect.as_deref(), Some("127.0.0.1:9100"));
    let args = game(&["--inspect=127.0.0.1:9200"]).unwrap();
    assert_eq!(args.inspect.as_deref(), Some("127.0.0.1:9200"));
    assert_eq!(game(&[]).unwrap().inspect, None);
}

#[test]
fn run_takes_a_route_or_a_batch_with_flags_of_their_own() {
    let call = |args: &[&str]| match Cli::try_parse_from([&["acacia", "run"], args].concat()) {
        Ok(Cli {
            command: Commands::Run { project, call, .. },
            ..
        }) => Ok((project, call)),
        Ok(_) => panic!("{args:?} are not a run"),
        Err(error) => Err(error.kind()),
    };
    let (project, one) = call(&[api::PROJECT_CHECK, "--args", "{}", "--project", "game", "--atomic"]).unwrap();
    assert!(one.is_given() && one.atomic);
    assert_eq!(project, std::path::Path::new("game"));
    assert_eq!(one.route.as_deref(), Some(api::PROJECT_CHECK));
    assert_eq!(one.args.as_deref(), Some("{}"));
    let (_, batch) = call(&["--batch", "[]", "--expect-revision", "3"]).unwrap();
    assert!(batch.is_given());
    assert_eq!((batch.batch.as_deref(), batch.expect_revision), (Some("[]"), Some(3)));

    use clap::error::ErrorKind::{ArgumentConflict, MissingRequiredArgument};
    for (args, kind) in [
        (&[api::PROJECT_CHECK, "--batch", "[]"][..], ArgumentConflict),
        (&["--args", "{}"], MissingRequiredArgument),
        (&["--batch", "[]", "--args", "{}"], ArgumentConflict),
        (&["--atomic"], MissingRequiredArgument),
        (&["--expect-revision", "3"], MissingRequiredArgument),
    ] {
        assert_eq!(call(args).unwrap_err(), kind, "{args:?}");
    }
    if cfg!(not(feature = "run")) {
        assert_eq!(call(&[]).unwrap_err(), MissingRequiredArgument);
    }
}

#[cfg(feature = "run")]
#[test]
fn run_refuses_a_game_flag_with_a_route() {
    for flag in [
        &["--profile", "dev"][..],
        &["--target", "web"],
        &["--role", "client"],
        &["--smoke-seconds", "1"],
        &["--web-port", "0"],
        &["--no-open"],
        &["--watch"],
        &["--inspect=127.0.0.1:0"],
        &["--plan", "versus"],
    ] {
        for call in [&[api::PROJECT_RUN][..], &["--batch", "[]"]] {
            let error = game(&[flag, call].concat()).err().unwrap();
            assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict, "{flag:?}");
        }
    }
}

#[cfg(feature = "import")]
#[test]
fn import_model_subcommand_parses() {
    let cli = Cli::try_parse_from(["acacia", "import", "model.fbx"]).expect("source import should parse");
    assert!(matches!(cli.command, Commands::Import { source: Some(_), .. }));
}

#[cfg(feature = "import")]
#[test]
fn import_role_flag_and_default_select_the_target_texture_policy() {
    let editor = Cli::try_parse_from([
        "acacia",
        "import",
        "--project",
        ".",
        "--target",
        "linux",
        "--role",
        "editor",
    ])
    .expect("editor import role should parse");
    let Commands::Import { target, role, .. } = editor.command else {
        panic!("expected import command");
    };
    let editor_target = acacia_asset::ImportTarget::for_role(&target, role).unwrap();
    assert_eq!(editor_target.role(), ImportRole::Editor);
    assert_eq!(
        editor_target.texture_format(),
        acacia_asset::TextureFormatOverride::Original
    );

    let default = Cli::try_parse_from(["acacia", "import", "--project", ".", "--target", "linux"])
        .expect("default import role should parse");
    let Commands::Import { target, role, .. } = default.command else {
        panic!("expected import command");
    };
    let default_target = acacia_asset::ImportTarget::for_role(&target, role).unwrap();
    assert_eq!(default_target.role(), ImportRole::Client);
    assert_eq!(default_target.texture_format(), acacia_asset::TextureFormatOverride::Bc);
}

#[test]
#[cfg(all(feature = "build", feature = "run"))]
fn build_role_selects_the_client_or_the_dedicated_server() {
    for (args, expected) in [
        (&["acacia", "build"][..], RuntimeRole::Client),
        (&["acacia", "build", "--role", "client"][..], RuntimeRole::Client),
        (&["acacia", "build", "--role", "server"][..], RuntimeRole::Server),
    ] {
        match Cli::try_parse_from(args).unwrap().command {
            Commands::Build { role, .. } => assert_eq!(role, expected, "{args:?}"),
            _ => panic!("expected build command"),
        }
    }
}

#[test]
#[cfg(all(feature = "build", feature = "run"))]
fn run_keeps_client_default_and_accepts_the_server_role() {
    let args = game(&[]).unwrap();
    assert_eq!((args.target, args.role), (None, RuntimeRole::Client));
    let args = game(&["--role", "server"]).unwrap();
    assert_eq!((args.target, args.role), (None, RuntimeRole::Server));
}

#[test]
#[cfg(all(feature = "build", feature = "run"))]
fn a_product_role_is_client_or_server_and_the_server_flag_is_gone() {
    let error = Cli::try_parse_from(["acacia", "build", "--role", "editor"])
        .err()
        .expect("the editor is not a product role");
    assert!(
        error
            .to_string()
            .contains("unknown role 'editor'; expected client or server"),
        "{error}"
    );
    assert!(Cli::try_parse_from(["acacia", "run", "--role", "editor"]).is_err());
    assert!(Cli::try_parse_from(["acacia", "build", "--server"]).is_err());
    assert!(Cli::try_parse_from(["acacia", "run", "--server"]).is_err());
}

#[test]
#[cfg(feature = "build")]
fn build_defaults_to_no_managed_mode_override() {
    let cli = Cli::try_parse_from(["acacia", "build"]).unwrap();
    match cli.command {
        Commands::Build { managed_mode, .. } => assert_eq!(managed_mode, None),
        _ => panic!("expected build command"),
    }
}

#[test]
#[cfg(feature = "build")]
fn build_accepts_managed_mode_flag() {
    for value in ["coreclr", "nativeaot"] {
        let cli = Cli::try_parse_from(["acacia", "build", "--managed-mode", value]).unwrap();
        match cli.command {
            Commands::Build { managed_mode, .. } => {
                assert_eq!(managed_mode.as_deref(), Some(value))
            }
            _ => panic!("expected build command"),
        }
    }
}

#[test]
#[cfg(feature = "build")]
fn build_accepts_host_profile_flag() {
    let cli = Cli::try_parse_from(["acacia", "build", "--host", "handheld"]).unwrap();
    match cli.command {
        Commands::Build { host, .. } => assert_eq!(host.as_deref(), Some("handheld")),
        _ => panic!("expected build command"),
    }
}

#[test]
#[cfg(feature = "build")]
fn build_managed_mode_help_names_both_runtimes() {
    use clap::CommandFactory;
    let command = Cli::command();
    let build = command
        .get_subcommands()
        .find(|sub| sub.get_name() == "build")
        .expect("build subcommand exists");
    let arg = build
        .get_arguments()
        .find(|arg| arg.get_id() == "managed_mode")
        .expect("build has a --managed-mode argument");
    let help = arg.get_help().map(|help| help.to_string()).unwrap_or_default();
    assert!(help.contains("coreclr"), "help should name coreclr: {help}");
    assert!(help.contains("nativeaot"), "help should name nativeaot: {help}");
}
#[test]
fn help_uses_the_canonical_command_name_for_windows_executable_paths() {
    for executable in [r"C:\portable\acacia.exe", "acacia.exe"] {
        let help = Cli::try_parse_from([executable, "--help"])
            .err()
            .expect("help stops parsing");
        assert_eq!(help.kind(), clap::error::ErrorKind::DisplayHelp);
        assert!(help.to_string().contains("Usage: acacia [OPTIONS] <COMMAND>"));
        let help = Cli::try_parse_from([executable, "pkg", "--help"])
            .err()
            .expect("subcommand help stops parsing");
        assert!(help.to_string().contains("Usage: acacia pkg [OPTIONS] <COMMAND>"));
    }
}

#[test]
fn global_trace_out_parses_across_subcommands() {
    let before = Cli::try_parse_from(["acacia", "--trace-out", "/tmp/cli.trace.json", "doctor"]).unwrap();
    assert_eq!(before.trace_out, Some(PathBuf::from("/tmp/cli.trace.json")));
    assert!(matches!(before.command, Commands::Doctor { .. }));

    let after = Cli::try_parse_from(["acacia", "check", "--trace-out=/tmp/check.trace.json", "--json"]).unwrap();
    assert_eq!(after.trace_out, Some(PathBuf::from("/tmp/check.trace.json")));
    assert!(matches!(after.command, Commands::Check(args) if args.json));
}

#[cfg(feature = "acacia-agent")]
#[test]
fn mcp_takes_its_own_options_and_the_global_trace_out() {
    let mcp = ["acacia", "mcp", "--socket", "/editor.sock"];
    for trace_out in [
        &["--trace-out", "/tmp/mcp.trace.json"][..],
        &["--trace-out=/tmp/mcp.trace.json"],
    ] {
        let cli = Cli::try_parse_from([&mcp[..], trace_out].concat()).unwrap();
        assert_eq!(cli.trace_out, Some(PathBuf::from("/tmp/mcp.trace.json")));
        assert!(matches!(cli.command, Commands::Mcp(_)));
    }
    assert!(Cli::try_parse_from([&mcp[..], &["--trace-out"]].concat()).is_err());
}

/// The MCP server comes with the agent package and is no part of a build without it.
#[cfg(not(feature = "acacia-agent"))]
#[test]
fn mcp_is_no_command_without_the_agent_package() {
    let error = Cli::try_parse_from(["acacia", "mcp"]).err().unwrap();
    assert_eq!(error.kind(), clap::error::ErrorKind::InvalidSubcommand);
}

#[cfg(feature = "build")]
#[test]
fn build_accepts_json_flag() {
    let cli = Cli::try_parse_from(["acacia", "build", "--json"]).unwrap();
    assert!(matches!(cli.command, Commands::Build { json: true, .. }));
}

#[cfg(feature = "import")]
#[test]
fn import_accepts_json_flag() {
    let cli = Cli::try_parse_from(["acacia", "import", "--json"]).unwrap();
    assert!(matches!(cli.command, Commands::Import { json: true, .. }));
}

#[cfg(feature = "import")]
#[test]
fn import_takes_an_import_cache_retry_for_the_assets_folder() {
    let cli =
        Cli::try_parse_from(["acacia", "import", "--import-cache-retry", "off"]).expect("import parses the retry");
    let Commands::Import { import_cache_retry, .. } = cli.command else {
        panic!("expected import");
    };
    assert_eq!(import_cache_retry, Some(ImportCacheRetry::Off));

    let cli = Cli::try_parse_from(["acacia", "import"]).expect("import parses without the retry");
    let Commands::Import { import_cache_retry, .. } = cli.command else {
        panic!("expected import");
    };
    assert_eq!(import_cache_retry, None, "the project manifest decides");

    for refused in [
        &["acacia", "import", "--import-cache-retry", "twice"][..],
        &["acacia", "import", "model.glb", "--import-cache-retry", "once"],
    ] {
        assert!(Cli::try_parse_from(refused).is_err(), "{refused:?}");
    }
}

#[cfg(feature = "build")]
#[test]
fn build_takes_an_import_cache_retry() {
    let cli = Cli::try_parse_from(["acacia", "build", "--import-cache-retry", "once"]).expect("build parses the retry");
    let Commands::Build { import_cache_retry, .. } = cli.command else {
        panic!("expected build");
    };
    assert_eq!(import_cache_retry.as_deref(), Some("once"));
    assert!(Cli::try_parse_from(["acacia", "build", "--import-cache-retry", "always"]).is_err());
}

#[test]
fn default_log_filter_uses_warn_and_switches_to_info_for_editor_host() {
    let doctor = Cli::try_parse_from(["acacia", "doctor"]).unwrap();
    assert_eq!(default_log_filter(&doctor.command), "warn");

    #[cfg(feature = "editor")]
    {
        let route = Cli::try_parse_from(["acacia", "run", "Acacia.Editor.Session.Status"]).unwrap();
        assert_eq!(default_log_filter(&route.command), "warn");

        let host = Cli::try_parse_from(["acacia", "internal", "editor-host", "--project", "."]).unwrap();
        assert_eq!(default_log_filter(&host.command), "info");
    }
}

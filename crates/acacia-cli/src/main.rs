use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[cfg(feature = "import")]
use acacia_asset::ImportRole;
#[cfg(feature = "build")]
use acacia_asset::RuntimeRole;
#[cfg(any(feature = "build", feature = "run"))]
use acacia_build::TargetPlatform;
#[cfg(feature = "build")]
use acacia_build::{
    BuildOptions, ManagedHostMode, SizeReportOptions, build_project_report_outcome, cmd_build_with_options,
};
#[cfg(feature = "lighting")]
use acacia_cli::bake_lighting::BuildAction;
use acacia_cli::check::{CheckArgs, cmd_check};
use acacia_cli::error::CliError;
#[cfg(feature = "acacia-agent")]
use acacia_cli::mcp::{McpArgs, cmd_mcp};
use acacia_cli::merge_tool::cmd_merge_tool;
use acacia_cli::new_project::cmd_new;
use acacia_cli::pkg;
#[cfg(feature = "editor")]
use acacia_editor_cli::{EditorAction, cmd_editor};
#[cfg(feature = "import")]
use acacia_import_cli::{cmd_import, cmd_import_report, cmd_import_source};
use acacia_launcher::store::LauncherStore;
#[cfg(any(feature = "build", feature = "import"))]
use acacia_project::manifest::ImportCacheRetry;
#[cfg(feature = "run")]
use acacia_run::{cmd_run, cmd_run_server};

#[derive(Parser)]
#[command(name = "acacia", bin_name = "acacia", about = "Acacia game engine CLI", version = acacia_engine_identity::ENGINE_DESCRIPTION)]
struct Cli {
    /// Write a Chrome/Perfetto multi-process trace JSON file.
    #[arg(long, global = true, value_name = "PATH")]
    trace_out: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Diagnose the local project and development toolchain.
    Doctor {
        /// Project to diagnose; defaults to the current directory when it contains a project.
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Discover and run authored project tests.
    #[cfg(feature = "test")]
    Test {
        #[command(subcommand)]
        action: acacia_cli::project_test::TestAction,
    },
    /// Build an Acacia project for a target platform.
    #[cfg(feature = "build")]
    #[command(args_conflicts_with_subcommands = true)]
    Build {
        /// Build something other than the player.
        #[cfg(feature = "lighting")]
        #[command(subcommand)]
        action: Option<BuildAction>,

        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,

        /// Build profile: dev or release (size-tuned; knobs in [build.release]).
        #[arg(long, default_value = "dev")]
        profile: String,

        /// Target platform (e.g. windows, linux, macos, web). Defaults to host.
        #[arg(long)]
        target: Option<String>,

        /// Named host profile from `[build.host.<name>]`.
        #[arg(long)]
        host: Option<String>,

        /// Product role: client, or server for the dedicated server.
        #[arg(long, default_value = "client", value_parser = parse_runtime_role)]
        role: RuntimeRole,

        /// Print the per-component bundle size report after the build.
        #[arg(long)]
        size_report: bool,

        /// Size reference in bytes used to calculate an informational bundle
        /// delta. It never changes whether the build succeeds.
        #[arg(long, requires = "size_report")]
        size_reference: Option<u64>,

        /// Override the managed scripting runtime: `coreclr` or `nativeaot`.
        /// Takes precedence over `[scripting].runtime` in acacia.toml. Valid
        /// only for desktop release builds; rejected for web and device
        /// (iOS/Android) targets and the dev profile, whose runtime is fixed.
        #[arg(long)]
        managed_mode: Option<String>,

        /// Destination directory for the player bundle, relative to the project.
        #[arg(long)]
        output_path: Option<PathBuf>,

        /// Project-relative startup node override for this build.
        #[arg(long)]
        startup_node_asset: Option<String>,

        /// Requested AOT state; must match targets whose runtime is fixed.
        #[arg(long, num_args = 1, conflicts_with = "managed_mode")]
        aot: Option<bool>,

        /// Whether an import step that fails after reading an import cache
        /// entry clears it and imports its source again: once or off.
        /// Defaults to `[assets] import_cache_retry` in acacia.toml.
        #[arg(long, value_parser = parse_import_cache_retry)]
        import_cache_retry: Option<ImportCacheRetry>,

        /// Emit structured build telemetry JSON on stdout.
        #[arg(long)]
        json: bool,
    },

    /// Remove the build products of an Acacia project and their caches.
    ///
    /// Without a selector every product is removed. Other folders of builds, the
    /// import and package caches and the caches shared by products stay.
    #[cfg(feature = "build")]
    Clean {
        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,

        /// Remove only the products of this role: client or server.
        #[arg(long, value_parser = parse_runtime_role)]
        role: Option<RuntimeRole>,

        /// Remove only the products of this target platform (e.g. linux, web).
        #[arg(long)]
        target: Option<String>,

        /// Remove only the products of this build profile: dev or release.
        #[arg(long)]
        profile: Option<String>,
    },

    /// Build and run an Acacia project.
    ///
    /// Desktop launches the packaged application. Android installs an APK
    /// over adb and launches its NativeActivity. iOS Simulator builds the generated Xcode project,
    /// installs the `.app`, and launches it via `simctl`. Web serves the bundle
    /// on localhost and opens it in the default browser.
    #[cfg(feature = "run")]
    Run {
        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,

        /// Build profile: dev or release (size-tuned; knobs in [build.release]).
        #[arg(long, default_value = "dev")]
        profile: String,

        /// Target platform. Defaults to the native host.
        #[arg(long)]
        target: Option<String>,

        /// Product role: client, or server for the dedicated server.
        #[arg(long, default_value = "client", value_parser = parse_runtime_role)]
        role: RuntimeRole,

        /// After launch, wait this many seconds, assert the app is still alive,
        /// then terminate it. Intended for verifier smoke runs.
        #[arg(long)]
        smoke_seconds: Option<u64>,

        /// Local port for Web Build & Run. Omit or pass 0 for an available port.
        #[arg(long)]
        web_port: Option<u16>,

        /// Serve a Web target without opening the default browser.
        #[arg(long, default_value_t = false)]
        no_open: bool,

        /// Build and launch again whenever the project changes, until Ctrl-C.
        #[arg(long, conflicts_with = "smoke_seconds")]
        watch: bool,

        /// Expose the remote inspection endpoint (defaults to 127.0.0.1:0).
        #[arg(long, value_name = "ADDR:PORT", num_args = 0..=1, default_missing_value = "127.0.0.1:0")]
        inspect: Option<String>,
    },

    /// Create a new Acacia project.
    New {
        /// Name of the project (also the directory name).
        name: String,

        /// Overwrite existing directory.
        #[arg(long)]
        force: bool,

        #[arg(long, default_value = "sample-3d-minimal", help = template_help())]
        template: String,

        /// Skip the `git init` step the scaffold runs by default.
        #[arg(long)]
        no_git: bool,
    },

    /// Internal integrations.
    #[command(hide = true)]
    Internal {
        #[command(subcommand)]
        action: InternalAction,
    },

    /// Check a project, node file, staged input, or DLC catalog without modifying it.
    Check(CheckArgs),

    /// Import every asset in `<project>/assets` for the exact target.
    /// Publishes the registry, target manifests, and artifacts as one project
    /// import-store generation under `<project>/caches/imports/`.
    #[cfg(feature = "import")]
    Import {
        /// External model source to stage with its dependencies before importing.
        source: Option<PathBuf>,

        /// Path to the project directory (must contain an `assets/` folder).
        #[arg(long, default_value = ".")]
        project: PathBuf,

        /// Exact target platform to import for.
        #[arg(long, default_value_t = default_import_target())]
        target: String,

        /// Import role: editor, client, or server.
        #[arg(long, default_value = "client", value_parser = parse_import_role)]
        role: ImportRole,

        /// Copy the committed generation into the tracked `<project>/imports/`
        /// baseline so a collaborator receives this asset-id map.
        #[arg(long)]
        publish_baseline: bool,

        /// Emit structured import telemetry JSON on stdout.
        #[arg(long)]
        json: bool,

        /// Whether an import step that fails after reading an import cache
        /// entry clears it and imports its source again: once or off.
        /// Defaults to `[assets] import_cache_retry` in acacia.toml.
        #[arg(long, value_parser = parse_import_cache_retry, conflicts_with = "source")]
        import_cache_retry: Option<ImportCacheRetry>,
    },

    /// Manage package dependencies.
    Pkg {
        #[command(subcommand)]
        action: PkgAction,
    },

    /// Invoke tools in a live editor or an independent headless authoring session.
    #[cfg(feature = "editor")]
    Editor {
        #[command(subcommand)]
        action: EditorAction,
    },

    /// Serve MCP, so an agent can drive a live editor or a headless authoring session.
    #[cfg(feature = "acacia-agent")]
    Mcp(McpArgs),
}

#[derive(Subcommand)]
enum InternalAction {
    #[cfg(feature = "editor")]
    Editor {
        #[arg(long)]
        project: Option<PathBuf>,
        #[command(subcommand)]
        action: acacia_editor_cli::InternalEditorAction,
    },
    #[cfg(feature = "editor")]
    EditorHost {
        #[arg(long)]
        project: PathBuf,
        #[arg(long)]
        socket: PathBuf,
        /// Stop after this many seconds with no client and no work.
        #[arg(long)]
        idle_timeout: Option<u64>,
    },
    /// Three-way merge driver for .acacia node files.
    MergeDriver {
        base: PathBuf,
        ours: PathBuf,
        theirs: PathBuf,
        #[arg(long)]
        path_label: Option<String>,
    },
    /// Prepare the woven managed engine assembly and MSBuild state for Acacia.Sdk.
    #[cfg(feature = "build")]
    PrepareSdk {
        #[arg(long)]
        project: PathBuf,
        #[arg(long, default_value = "Debug")]
        configuration: String,
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long, default_value_t = false)]
        editor: bool,
        #[arg(long, default_value_t = false)]
        browser: bool,
        #[arg(long, default_value_t = false)]
        native_aot: bool,
        #[arg(long, default_value = "client", value_parser = parse_runtime_role)]
        role: RuntimeRole,
        #[arg(long, default_value_t = false)]
        test_assembly: bool,
        #[arg(long, default_value_t = false)]
        standalone: bool,
    },
}

fn template_help() -> String {
    let live_ids = acacia_project::scaffold::bundled_template_presets()
        .map(|presets| {
            presets
                .into_iter()
                .map(|preset| preset.id)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_else(|_| "unavailable".to_string());
    format!("Exact project template id. Valid template ids: {live_ids}.")
}

#[cfg(feature = "import")]
fn default_import_target() -> String {
    acacia_asset::ImportTarget::editor().platform().to_string()
}

#[cfg(any(feature = "build", feature = "import"))]
fn parse_import_cache_retry(value: &str) -> Result<ImportCacheRetry, String> {
    match value {
        "once" => Ok(ImportCacheRetry::Once),
        "off" => Ok(ImportCacheRetry::Off),
        _ => Err(format!("unknown import cache retry '{value}'; expected once or off")),
    }
}

#[cfg(feature = "build")]
fn parse_runtime_role(value: &str) -> Result<RuntimeRole, String> {
    match value {
        "client" => Ok(RuntimeRole::Client),
        "server" => Ok(RuntimeRole::Server),
        _ => Err(format!("unknown role '{value}'; expected client or server")),
    }
}

#[cfg(feature = "import")]
fn parse_import_role(value: &str) -> Result<ImportRole, String> {
    match value {
        "editor" => Ok(ImportRole::Editor),
        "client" => Ok(ImportRole::Client),
        "server" => Ok(ImportRole::Server),
        _ => Err(format!(
            "unknown import role '{value}'; expected editor, client, or server"
        )),
    }
}

#[derive(Subcommand)]
enum PkgAction {
    /// Add a package dependency.
    Add {
        /// Git URL or package name (or local path with --path).
        name_or_url: String,

        /// Pin to a specific git tag.
        #[arg(long)]
        tag: Option<String>,

        /// Track a git branch.
        #[arg(long)]
        branch: Option<String>,

        /// Treat the argument as a local path.
        #[arg(long)]
        path: bool,

        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,
    },

    /// Remove a package dependency.
    Remove {
        /// Package name to remove.
        name: String,

        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,
    },

    /// Update package dependencies.
    Update {
        /// Update only this package (and its transitive deps).
        name: Option<String>,

        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,
    },

    /// Install packages from lockfile.
    Install {
        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,
    },

    /// List installed packages.
    List {
        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,
    },

    /// Print the machine-local package override file path.
    OverridePath {
        /// Create an empty override file if it does not exist.
        #[arg(long)]
        create: bool,

        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,
    },

    /// Create a new package scaffold.
    New {
        /// Package name (also the directory name).
        name: String,
    },

    /// Publish a package (bump version, tag, and push).
    Publish {
        /// Path to the package directory.
        #[arg(long, default_value = ".")]
        package: PathBuf,

        /// Version to publish (semver).
        version: String,
    },
}

#[cfg(any(feature = "build", feature = "run"))]
fn default_native_target() -> Result<TargetPlatform, CliError> {
    if let Some(target) = TargetPlatform::detect_native_host() {
        return Ok(target);
    }

    let os_target = TargetPlatform::detect_host();
    Err(CliError::UnsupportedHostArchitecture {
        target: os_target,
        expected_arch: os_target
            .fixed_architecture()
            .expect("detected host platforms have a fixed architecture"),
        host_arch: std::env::consts::ARCH,
    })
}

fn default_log_filter(command: &Commands) -> &'static str {
    #[cfg(feature = "editor")]
    if matches!(
        command,
        Commands::Internal {
            action: InternalAction::EditorHost { .. }
        }
    ) {
        return "info";
    }
    #[cfg(not(feature = "editor"))]
    let _ = command;
    "warn"
}

fn main() -> std::process::ExitCode {
    #[cfg(feature = "editor")]
    {
        // SAFETY: the first statement of `main`, before any thread starts.
        unsafe { acacia_editor_cli::enable_modifiable_assemblies() };
        acacia_editor_cli::EnvOverrides::read(|name| std::env::var_os(name)).install();
    }
    let cli = Cli::parse();
    let default_filter = default_log_filter(&cli.command);
    let _trace_guard = match acacia_process_supervisor::init_process_logging(
        acacia_process_supervisor::TraceConfig::new(cli.trace_out),
        default_filter,
        {
            #[cfg(feature = "editor")]
            {
                Some(Box::new(acacia_editor_cli::console_tracing_layer()))
            }
            #[cfg(not(feature = "editor"))]
            {
                None
            }
        },
    ) {
        Ok(guard) => guard,
        Err(error) => {
            eprintln!("error: failed to initialize tracing: {error}");
            return std::process::ExitCode::FAILURE;
        }
    };

    match run_cli(cli.command) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            error.exit_code().into()
        }
    }
}

fn run_cli(command: Commands) -> Result<(), CliError> {
    match command {
        Commands::Doctor { project, json } => acacia_cli::doctor::cmd_doctor(project.as_deref(), json),
        #[cfg(feature = "test")]
        Commands::Test { action } => acacia_cli::project_test::cmd_test(action),
        #[cfg(feature = "lighting")]
        Commands::Build {
            action:
                Some(BuildAction::Lighting {
                    scene,
                    project,
                    profile,
                }),
            ..
        } => acacia_cli::bake_lighting::cmd_bake_lighting(&project, &scene, profile.as_deref()),

        #[cfg(feature = "build")]
        Commands::Build {
            #[cfg(feature = "lighting")]
                action: None,
            project,
            profile,
            target,
            host,
            role,
            size_report,
            size_reference,
            managed_mode,
            output_path,
            startup_node_asset,
            aot,
            import_cache_retry,
            json,
        } => {
            let profile = profile.parse()?;
            let target = match target {
                Some(t) => t.parse()?,
                None if role.is_server() => default_native_target()?,
                None => TargetPlatform::detect_host(),
            };
            let managed_mode = managed_mode.map(|value| value.parse::<ManagedHostMode>()).transpose()?;
            let build_options = BuildOptions {
                size_report: size_report.then_some(SizeReportOptions {
                    reference_bytes: size_reference,
                }),
                managed_mode,
                bundle_dir: output_path,
                startup_node_asset,
                aot,
                host,
                import_cache_retry,
                overrides: acacia_build::EnvOverrides::read(|name| std::env::var_os(name)),
                ..Default::default()
            };
            if json {
                let (report, outcome) = build_project_report_outcome(&project, profile, target, role, build_options);
                let rendered = serde_json::to_string_pretty(&report)?;
                println!("{rendered}");
                outcome.map(|_| ()).map_err(Into::into)
            } else {
                cmd_build_with_options(&project, profile, target, role, build_options)
                    .map(|_| ())
                    .map_err(Into::into)
            }
        }

        #[cfg(feature = "build")]
        Commands::Clean {
            project,
            role,
            target,
            profile,
        } => {
            let selector = acacia_build::CleanSelector {
                role,
                target: target.map(|target| target.parse()).transpose()?,
                profile: profile.map(|profile| profile.parse()).transpose()?,
            };
            for path in acacia_build::clean_products(&project, &selector).map_err(acacia_build::BuildError::from)? {
                println!("removed {}", path.display());
            }
            Ok(())
        }

        #[cfg(feature = "run")]
        Commands::Run {
            watch: true, project, ..
        } => acacia_cli::watch::rerun_on_change(&acacia_cli::watch::project_inputs(&project)),

        #[cfg(feature = "run")]
        Commands::Run {
            watch: false,
            project,
            profile,
            target,
            role,
            smoke_seconds,
            web_port,
            no_open,
            inspect,
        } => {
            let profile = match profile.parse() {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            };
            let target = match target {
                Some(target) => match target.parse() {
                    Ok(target) => target,
                    Err(e) => {
                        eprintln!("error: {e}");
                        std::process::exit(1);
                    }
                },
                None => match default_native_target() {
                    Ok(target) => target,
                    Err(error) => {
                        eprintln!("error: {error}");
                        std::process::exit(1);
                    }
                },
            };
            if role.is_server() {
                if smoke_seconds.is_some() {
                    Err(CliError::ServerSmokeUnsupported)
                } else {
                    let overrides = acacia_build::EnvOverrides::read(|name| std::env::var_os(name));
                    cmd_run_server(&project, profile, target, overrides, inspect.as_deref()).map_err(Into::into)
                }
            } else {
                cmd_run(
                    &project,
                    profile,
                    target,
                    smoke_seconds,
                    web_port,
                    !no_open,
                    inspect.as_deref(),
                )
                .map_err(Into::into)
            }
        }

        Commands::New {
            name,
            force,
            template,
            no_git,
        } => cmd_new(&LauncherStore::discover()?, &name, force, &template, no_git),

        Commands::Internal { action } => match action {
            #[cfg(feature = "editor")]
            InternalAction::Editor { project, action } => {
                acacia_editor_cli::cmd_internal_editor(project.as_deref(), action).map_err(Into::into)
            }
            #[cfg(feature = "editor")]
            InternalAction::EditorHost {
                project,
                socket,
                idle_timeout,
            } => acacia_editor_cli::serve_headless(&project, &socket, idle_timeout.map(std::time::Duration::from_secs))
                .map_err(Into::into),
            InternalAction::MergeDriver {
                base,
                ours,
                theirs,
                path_label,
            } => cmd_merge_tool(&base, &ours, &theirs, path_label.as_deref()),
            #[cfg(feature = "build")]
            InternalAction::PrepareSdk {
                project,
                configuration,
                state_dir,
                editor,
                browser,
                native_aot,
                role,
                test_assembly,
                standalone,
            } => acacia_build::build::prepare_sdk(&acacia_build::build::SdkPrepareOptions {
                project_dir: project,
                configuration,
                state_dir,
                editor,
                browser,
                native_aot,
                role,
                test_assembly,
                standalone,
            })
            .map(|_| ())
            .map_err(Into::into),
        },

        Commands::Check(args) => cmd_check(args),

        #[cfg(feature = "import")]
        Commands::Import {
            source,
            project,
            target,
            role,
            publish_baseline,
            json,
            import_cache_retry,
        } => {
            if let Some(path) = source {
                let report = cmd_import_source(&project, &path, &target, role, publish_baseline)?;
                if json {
                    let rendered = serde_json::to_string_pretty(&report)?;
                    println!("{rendered}");
                } else {
                    eprintln!("imported model: {}", report.staged_path.display());
                    eprintln!("  asset id: {}", report.asset_id);
                    if !report.staged_dependencies.is_empty() {
                        eprintln!("  staged {} dependency file(s)", report.staged_dependencies.len());
                    }
                    if !report.imported_texture_ids.is_empty() {
                        eprintln!("  imported {} texture asset(s)", report.imported_texture_ids.len());
                    }
                }
                Ok(())
            } else if json {
                let report = cmd_import_report(&project, &target, role, publish_baseline, import_cache_retry)?;
                let rendered = serde_json::to_string_pretty(&report)?;
                println!("{rendered}");
                Ok(())
            } else {
                cmd_import(&project, &target, role, publish_baseline, import_cache_retry).map_err(Into::into)
            }
        }

        Commands::Pkg { action } => {
            let _span = tracing::info_span!(target: "acacia::cli", "pkg").entered();
            match action {
                PkgAction::Add {
                    name_or_url,
                    tag,
                    branch,
                    path,
                    project,
                } => pkg::cmd_pkg_add(&project, &name_or_url, tag.as_deref(), branch.as_deref(), path),
                PkgAction::Remove { name, project } => pkg::cmd_pkg_remove(&project, &name),
                PkgAction::Update { name, project } => pkg::cmd_pkg_update(&project, name.as_deref()),
                PkgAction::Install { project } => pkg::cmd_pkg_install(&project),
                PkgAction::List { project } => pkg::cmd_pkg_list(&project),
                PkgAction::OverridePath { create, project } => pkg::cmd_pkg_override_path(&project, create),
                PkgAction::New { name } => pkg::cmd_pkg_new(&name),
                PkgAction::Publish { package, version } => pkg::cmd_pkg_publish(&package, &version),
            }
        }

        #[cfg(feature = "editor")]
        Commands::Editor { action } => cmd_editor(action).map_err(Into::into),

        #[cfg(feature = "acacia-agent")]
        Commands::Mcp(args) => cmd_mcp(args),
    }
}

#[cfg(test)]
#[path = "tests/main/mod.rs"]
mod tests;

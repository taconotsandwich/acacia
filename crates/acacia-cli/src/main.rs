use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[cfg(any(feature = "build", feature = "run"))]
use acacia_build::TargetPlatform;
#[cfg(feature = "build")]
use acacia_build::{
    cmd_build_with_size_report, validate_dlc, BuildRole, ManagedRuntimeRequest, SizeReportOptions,
    DEFAULT_SIZE_CAP_BYTES,
};
#[cfg(any(feature = "build", feature = "run"))]
use acacia_cli::error::CliError;
use acacia_cli::merge_tool::cmd_merge_tool;
use acacia_cli::migrate::cmd_migrate_rename_materials;
use acacia_cli::new_project::cmd_new;
use acacia_cli::pkg;
#[cfg(feature = "editor")]
use acacia_editor_cli::{cmd_editor, EditorAction};
#[cfg(feature = "import")]
use acacia_import_cli::{cmd_import, cmd_import_model};
#[cfg(feature = "run")]
use acacia_run::{cmd_run, cmd_run_server};

#[derive(Parser)]
#[command(name = "acacia", about = "Acacia game engine CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Build an Acacia project for a target platform.
    #[cfg(feature = "build")]
    Build {
        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,

        /// Build profile: dev, release, or dist (size-tuned release).
        #[arg(long, default_value = "dev")]
        profile: String,

        /// Target platform (e.g. windows, linux, macos, web). Defaults to host.
        #[arg(long)]
        target: Option<String>,

        /// Build the dedicated server instead of the normal client project.
        #[arg(long)]
        server: bool,

        /// Path to a DLC catalog to validate. Requires --validate-against.
        #[arg(long)]
        dlc: Option<PathBuf>,

        /// Path to the base catalog to validate the DLC against. Requires --dlc.
        #[arg(long, requires = "dlc")]
        validate_against: Option<PathBuf>,

        /// Print the full per-component bundle size report table after the
        /// build. The one-line summary always prints regardless.
        #[arg(long)]
        size_report: bool,

        /// Size cap in bytes the bundle total is measured against. Report only;
        /// exceeding it never fails the build.
        #[arg(long, default_value_t = DEFAULT_SIZE_CAP_BYTES)]
        size_cap: u64,

        /// Override the managed scripting runtime: `coreclr` or `nativeaot`.
        /// Takes precedence over `[scripting].runtime` in acacia.toml. Valid
        /// only for desktop release/dist builds; rejected for web and device
        /// (iOS/Android) targets and the dev profile, whose runtime is fixed.
        #[arg(long)]
        managed_mode: Option<String>,
    },

    /// Build and run an Acacia project.
    ///
    /// Android assembles a debug APK, installs it over `adb`, and launches the
    /// NativeActivity. iOS Simulator builds the generated Xcode project,
    /// installs the `.app`, and launches it via `simctl`. Web serves the bundle
    /// on localhost and opens it in the default browser.
    #[cfg(feature = "run")]
    Run {
        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,

        /// Build profile: dev, release, or dist (size-tuned release).
        #[arg(long, default_value = "dev")]
        profile: String,

        /// Target platform. Defaults to Android, or the host with --server.
        /// Also supports `ios-sim` and `web`.
        #[arg(long)]
        target: Option<String>,

        /// Run the dedicated server instead of the normal client project.
        #[arg(long)]
        server: bool,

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
    },

    /// Create a new Acacia project.
    New {
        /// Name of the project (also the directory name).
        name: String,

        /// Overwrite existing directory.
        #[arg(long)]
        force: bool,

        #[arg(long, default_value = "default", help = template_help())]
        template: String,

        /// Skip the `git init` step the scaffold runs by default.
        #[arg(long)]
        no_git: bool,
    },

    /// Three-way merge driver for .acacia node files.
    MergeTool {
        /// Base (ancestor) file.
        base: PathBuf,

        /// Ours (current) file.
        ours: PathBuf,

        /// Theirs (other) file.
        theirs: PathBuf,

        /// Path label for diagnostics.
        #[arg(long)]
        path_label: Option<String>,
    },

    /// Rewrite legacy material/morph asset files into the `.acaciadata`
    /// envelope with the appropriate `type = "..."` header. Walks
    /// `<project>/assets/` recursively. Idempotent.
    MigrateRenameMaterials {
        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,
    },

    /// Import an external model file (.fbx, .gltf, .glb, .obj) into this
    /// project's assets/imported folder, staging everything it references.
    #[cfg(feature = "import")]
    ImportModel {
        /// Path to an external .fbx, .gltf, .glb, or .obj source file.
        path: PathBuf,

        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,
    },

    /// Import every asset in `<project>/assets` for the given platform profile.
    /// Writes cached artifacts under `<project>/.acacia-cache/imports/<profile>/`
    /// and updates `assets.registry` + `import.manifest`.
    #[cfg(feature = "import")]
    Import {
        /// Path to the project directory (must contain an `assets/` folder).
        project: PathBuf,

        /// Platform profile to import for: `desktop` (default), `mobile`, `web`.
        #[arg(long, default_value = "desktop")]
        profile: String,
    },

    /// Manage package dependencies.
    Pkg {
        #[command(subcommand)]
        action: PkgAction,
    },

    /// Run the editor backend without starting a UI.
    #[cfg(feature = "editor")]
    Editor {
        /// Project path to open before running the editor action.
        #[arg(long)]
        project: Option<PathBuf>,

        #[command(subcommand)]
        action: EditorAction,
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
    format!("Project template id, or 'default'. Valid template ids: {live_ids}.")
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
fn default_server_target() -> Result<TargetPlatform, CliError> {
    if let Some(target) = TargetPlatform::detect_native_host() {
        return Ok(target);
    }

    let os_target = TargetPlatform::detect_host();
    Err(CliError::Other(format!(
        "default server target '{}' is {}, but this host is {}; pass --target explicitly to cross-build it",
        os_target.package_token(),
        os_target.architecture(),
        std::env::consts::ARCH
    )))
}

fn main() {
    let cli = Cli::parse();

    let result = match cli.command {
        #[cfg(feature = "build")]
        Commands::Build {
            project,
            profile,
            target,
            server,
            dlc,
            validate_against,
            size_report,
            size_cap,
            managed_mode,
        } => {
            if let (Some(dlc_path), Some(base_path)) = (dlc, validate_against) {
                match validate_dlc(&dlc_path, &base_path) {
                    Ok(errors) if errors.is_empty() => {
                        eprintln!("DLC validation passed: no errors found");
                        Ok(())
                    }
                    Ok(errors) => {
                        for err in &errors {
                            eprintln!("error: {err}");
                        }
                        eprintln!("{} validation error(s) found", errors.len());
                        std::process::exit(1);
                    }
                    Err(e) => Err(e.into()),
                }
            } else {
                let profile = match profile.parse() {
                    Ok(p) => p,
                    Err(e) => {
                        eprintln!("error: {e}");
                        std::process::exit(1);
                    }
                };
                let target = match target {
                    Some(t) => match t.parse() {
                        Ok(t) => t,
                        Err(e) => {
                            eprintln!("error: {e}");
                            std::process::exit(1);
                        }
                    },
                    None if server => match default_server_target() {
                        Ok(target) => target,
                        Err(error) => {
                            eprintln!("error: {error}");
                            std::process::exit(1);
                        }
                    },
                    None => TargetPlatform::detect_host(),
                };
                let role = if server {
                    BuildRole::Server
                } else {
                    BuildRole::Client
                };
                let managed_mode = match managed_mode {
                    Some(value) => match value.parse::<ManagedRuntimeRequest>() {
                        Ok(mode) => Some(mode),
                        Err(e) => {
                            eprintln!("error: {e}");
                            std::process::exit(1);
                        }
                    },
                    None => None,
                };
                let size_options = SizeReportOptions {
                    full_table: size_report,
                    cap_bytes: size_cap,
                };
                cmd_build_with_size_report(
                    &project,
                    profile,
                    target,
                    role,
                    size_options,
                    managed_mode,
                )
                .map_err(Into::into)
            }
        }

        #[cfg(feature = "run")]
        Commands::Run {
            project,
            profile,
            target,
            server,
            smoke_seconds,
            web_port,
            no_open,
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
                None if server => match default_server_target() {
                    Ok(target) => target,
                    Err(error) => {
                        eprintln!("error: {error}");
                        std::process::exit(1);
                    }
                },
                None => TargetPlatform::Android,
            };
            if server {
                if smoke_seconds.is_some() {
                    Err(CliError::Other(
                        "--smoke-seconds is only available for device runs".to_string(),
                    ))
                } else {
                    cmd_run_server(&project, profile, target).map_err(Into::into)
                }
            } else {
                cmd_run(&project, profile, target, smoke_seconds, web_port, !no_open)
                    .map_err(Into::into)
            }
        }

        Commands::New {
            name,
            force,
            template,
            no_git,
        } => cmd_new(&name, force, &template, no_git),

        Commands::MergeTool {
            base,
            ours,
            theirs,
            path_label,
        } => cmd_merge_tool(&base, &ours, &theirs, path_label.as_deref()),

        Commands::MigrateRenameMaterials { project } => cmd_migrate_rename_materials(&project),

        #[cfg(feature = "import")]
        Commands::Import { project, profile } => cmd_import(&project, &profile).map_err(Into::into),

        #[cfg(feature = "import")]
        Commands::ImportModel { path, project } => cmd_import_model(&project, &path)
            .map_err(Into::into)
            .map(|report| {
                eprintln!("imported model: {}", report.staged_path.display());
                eprintln!("  asset id: {}", report.asset_id);
                if !report.staged_sidecars.is_empty() {
                    eprintln!("  staged {} sidecar(s)", report.staged_sidecars.len());
                }
                if !report.imported_sidecar_ids.is_empty() {
                    eprintln!(
                        "  imported {} sidecar asset(s)",
                        report.imported_sidecar_ids.len()
                    );
                }
                for missing in &report.missing_sidecars {
                    eprintln!("  warning: missing referenced sidecar {}", missing);
                }
            }),

        Commands::Pkg { action } => match action {
            PkgAction::Add {
                name_or_url,
                tag,
                branch,
                path,
                project,
            } => pkg::cmd_pkg_add(
                &project,
                &name_or_url,
                tag.as_deref(),
                branch.as_deref(),
                path,
            ),
            PkgAction::Remove { name, project } => pkg::cmd_pkg_remove(&project, &name),
            PkgAction::Update { name, project } => pkg::cmd_pkg_update(&project, name.as_deref()),
            PkgAction::Install { project } => pkg::cmd_pkg_install(&project),
            PkgAction::List { project } => pkg::cmd_pkg_list(&project),
            PkgAction::OverridePath { create, project } => {
                pkg::cmd_pkg_override_path(&project, create)
            }
            PkgAction::New { name } => pkg::cmd_pkg_new(&name),
            PkgAction::Publish { package, version } => pkg::cmd_pkg_publish(&package, &version),
        },

        #[cfg(feature = "editor")]
        Commands::Editor { project, action } => {
            cmd_editor(project.as_deref(), action).map_err(Into::into)
        }
    };

    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[cfg(feature = "import")]
    #[test]
    fn import_model_subcommand_parses() {
        let cli = Cli::try_parse_from(["acacia", "import-model", "model.fbx"])
            .expect("import-model should parse");
        assert!(matches!(cli.command, Commands::ImportModel { .. }));
    }

    #[cfg(feature = "import")]
    #[test]
    fn import_fbx_subcommand_is_gone() {
        // The old `import-fbx` name was folded into `import-model` (no alias), so
        // it must no longer parse as a known subcommand.
        assert!(Cli::try_parse_from(["acacia", "import-fbx", "model.fbx"]).is_err());
    }

    #[test]
    #[cfg(all(feature = "build", feature = "run"))]
    fn build_server_flag_replaces_headless_flag() {
        let cli = Cli::try_parse_from(["acacia", "build", "--server"]).unwrap();
        match cli.command {
            Commands::Build { server, .. } => assert!(server),
            _ => panic!("expected build command"),
        }

        assert!(Cli::try_parse_from(["acacia", "build", "--headless"]).is_err());
    }

    #[test]
    #[cfg(all(feature = "build", feature = "run"))]
    fn run_keeps_client_default_and_accepts_server_mode() {
        let cli = Cli::try_parse_from(["acacia", "run"]).unwrap();
        match cli.command {
            Commands::Run { target, server, .. } => {
                assert_eq!(target, None);
                assert!(!server);
            }
            _ => panic!("expected run command"),
        }

        let cli = Cli::try_parse_from(["acacia", "run", "--server"]).unwrap();
        match cli.command {
            Commands::Run { target, server, .. } => {
                assert_eq!(target, None);
                assert!(server);
            }
            _ => panic!("expected run command"),
        }
    }

    #[test]
    #[cfg(all(feature = "build", feature = "run"))]
    fn default_server_target_requires_the_host_architecture() {
        let os_target = TargetPlatform::detect_host();
        let resolved = default_server_target();
        if os_target.is_native_host() {
            assert_eq!(resolved.unwrap(), os_target);
        } else {
            let error = resolved.unwrap_err().to_string();
            assert!(error.contains(os_target.architecture()));
            assert!(error.contains(std::env::consts::ARCH));
        }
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
        let help = arg
            .get_help()
            .map(|help| help.to_string())
            .unwrap_or_default();
        assert!(help.contains("coreclr"), "help should name coreclr: {help}");
        assert!(
            help.contains("nativeaot"),
            "help should name nativeaot: {help}"
        );
    }
}

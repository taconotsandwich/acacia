use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[cfg(any(feature = "build", feature = "import"))]
use acacia_asset::ImportRole;
#[cfg(any(feature = "build", feature = "run"))]
use acacia_build::TargetPlatform;
#[cfg(feature = "build")]
use acacia_build::{
    BuildOptions, ManagedRuntimeRequest, SizeReportOptions, cmd_build_with_options, validate_dlc,
};
#[cfg(any(feature = "build", feature = "run"))]
use acacia_cli::error::CliError;
use acacia_cli::merge_tool::cmd_merge_tool;
use acacia_cli::new_project::cmd_new;
use acacia_cli::pkg;
use acacia_cli::validate_node::cmd_validate_node;
#[cfg(feature = "editor")]
use acacia_editor_cli::{EditorAction, cmd_editor};
#[cfg(feature = "import")]
use acacia_import_cli::{cmd_import, cmd_import_model};
#[cfg(feature = "run")]
use acacia_run::{cmd_run, cmd_run_server};

#[derive(Parser)]
#[command(name = "acacia", bin_name = "acacia", about = "Acacia game engine CLI", version = acacia_engine_identity::ENGINE_DESCRIPTION)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Discover and run authored project tests.
    #[cfg(feature = "test")]
    Test {
        #[command(subcommand)]
        action: acacia_cli::project_test::TestAction,
    },
    /// Build an Acacia project for a target platform.
    #[cfg(feature = "build")]
    Build {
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

        /// Build the dedicated server instead of the normal client project.
        #[arg(long)]
        server: bool,

        /// Path to a DLC catalog to validate. Requires --validate-against.
        #[arg(long)]
        dlc: Option<PathBuf>,

        /// Path to the base catalog to validate the DLC against. Requires --dlc.
        #[arg(long, requires = "dlc")]
        validate_against: Option<PathBuf>,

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

        /// Build profile: dev or release (size-tuned; knobs in [build.release]).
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

        #[arg(long, default_value = "sample-3d-minimal", help = template_help())]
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

    /// Validate an .acacia node file without modifying it.
    ValidateNode {
        /// Node file to validate, or - to read the staged contents from stdin.
        #[arg(default_value = "-")]
        path: PathBuf,

        /// Path label used in validation diagnostics.
        #[arg(long)]
        path_label: Option<String>,
    },

    /// Import an external model file (.fbx, .gltf, .glb, .obj) into this
    /// project's assets/imported folder with its discovered dependencies.
    #[cfg(feature = "import")]
    ImportModel {
        /// Path to an external .fbx, .gltf, .glb, or .obj source file.
        path: PathBuf,

        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,
    },

    /// Import every asset in `<project>/assets` for the exact target.
    /// Publishes the registry, target manifests, and artifacts as one project
    /// import-store generation under `<project>/caches/imports/`.
    #[cfg(feature = "import")]
    Import {
        /// Path to the project directory (must contain an `assets/` folder).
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
    },

    /// Bake a scene's probe volumes and lightmap targets. Import the project
    /// first.
    ///
    /// Writes `<scene>.lighting-probes-<node>.acaciadata` and
    /// `<scene>.lighting-lightmap-<node>.acaciadata` beside the scene.
    #[cfg(feature = "lighting")]
    BakeLighting {
        /// The scene's `.acacia` node file.
        scene: PathBuf,

        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,

        /// A `LightingBakeProfile` `.acaciadata` file. Defaults to 256
        /// samples and 3 bounces.
        #[arg(long)]
        profile: Option<PathBuf>,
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
    format!("Exact project template id. Valid template ids: {live_ids}.")
}

#[cfg(feature = "import")]
fn default_import_target() -> String {
    acacia_asset::ImportTarget::editor().platform().to_string()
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
fn default_server_target() -> Result<TargetPlatform, CliError> {
    if let Some(target) = TargetPlatform::detect_native_host() {
        return Ok(target);
    }

    let os_target = TargetPlatform::detect_host();
    Err(CliError::Other(format!(
        "default server target '{}' is {}, but this host is {}; pass --target explicitly to cross-build it",
        os_target.package_token(),
        os_target
            .fixed_architecture()
            .expect("detected host platforms have a fixed architecture"),
        std::env::consts::ARCH
    )))
}

fn main() {
    #[cfg(feature = "editor")]
    {
        // SAFETY: the first statement of `main`, before any thread starts.
        unsafe { acacia_editor_cli::enable_modifiable_assemblies() };
        acacia_editor_cli::EnvOverrides::read(|name| std::env::var_os(name)).install();
    }
    let cli = Cli::parse();

    let result = match cli.command {
        #[cfg(feature = "test")]
        Commands::Test { action } => acacia_cli::project_test::cmd_test(action),
        #[cfg(feature = "build")]
        Commands::Build {
            project,
            profile,
            target,
            host,
            server,
            dlc,
            validate_against,
            size_report,
            size_reference,
            managed_mode,
            output_path,
            startup_node_asset,
            aot,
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
                    ImportRole::Server
                } else {
                    ImportRole::Client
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
                let build_options = BuildOptions {
                    size_report: size_report.then_some(SizeReportOptions {
                        reference_bytes: size_reference,
                    }),
                    managed_mode,
                    bundle_dir: output_path,
                    startup_node_asset,
                    aot,
                    host,
                    overrides: acacia_build::EnvOverrides::read(|name| std::env::var_os(name)),
                    ..Default::default()
                };
                cmd_build_with_options(&project, profile, target, role, build_options)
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
                    let overrides = acacia_build::EnvOverrides::read(|name| std::env::var_os(name));
                    cmd_run_server(&project, profile, target, overrides).map_err(Into::into)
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

        Commands::ValidateNode { path, path_label } => {
            cmd_validate_node(&path, path_label.as_deref())
        }

        #[cfg(feature = "import")]
        Commands::Import {
            project,
            target,
            role,
            publish_baseline,
        } => cmd_import(&project, &target, role, publish_baseline).map_err(Into::into),

        #[cfg(feature = "import")]
        Commands::ImportModel { path, project } => cmd_import_model(&project, &path)
            .map_err(Into::into)
            .map(|report| {
                eprintln!("imported model: {}", report.staged_path.display());
                eprintln!("  asset id: {}", report.asset_id);
                if !report.staged_dependencies.is_empty() {
                    eprintln!(
                        "  staged {} dependency file(s)",
                        report.staged_dependencies.len()
                    );
                }
                if !report.imported_texture_ids.is_empty() {
                    eprintln!(
                        "  imported {} texture asset(s)",
                        report.imported_texture_ids.len()
                    );
                }
            }),

        #[cfg(feature = "lighting")]
        Commands::BakeLighting {
            scene,
            project,
            profile,
        } => acacia_cli::bake_lighting::cmd_bake_lighting(&project, &scene, profile.as_deref()),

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
#[path = "tests/main/mod.rs"]
mod tests;

use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use acacia_validation::EvidenceDigest;

use crate::scenario::reviewed_managed::{
    ManagedExternalFileArtifact, ManagedProducerArtifact, ManagedProducerFileArtifact,
    PRODUCER_FILES,
};

const ARTIFACT_ROOT: &str = "managed-artifacts";
const ASSEMBLY_RELATIVE: &str =
    "managed-artifacts/bin/ManagedRuntimeFixture/release/ManagedRuntimeFixture.dll";
const ENGINE_RELATIVE: &str =
    "managed-artifacts/bin/ManagedRuntimeFixture/release/Acacia.Engine.dll";
const FIELD_MAP_RELATIVE: &str =
    "managed-artifacts/bin/ManagedRuntimeFixture/release/field_map.bin";
const RUNTIME_CONFIG_RELATIVE: &str =
    "managed-artifacts/bin/ManagedRuntimeFixture/release/ManagedRuntimeFixture.runtimeconfig.json";
const SCRIPTS_RELATIVE: &str = "managed-artifacts/bin/ManagedRuntimeFixture/release";
const MISSING_EXPORT_RELATIVE: &str =
    "managed-artifacts/bin/ManagedMissingExport/release/ManagedMissingExport.dll";

pub(super) struct BuiltManagedFixture {
    root: PathBuf,
    toolchain: DotnetToolchain,
}

impl BuiltManagedFixture {
    pub(super) fn build(root: &Path) -> Self {
        let repository_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .expect("managed fixture repository root must canonicalize");
        let toolchain = DotnetToolchain::probe(&repository_root);
        let artifact_root = root.join(ARTIFACT_ROOT);
        let cli_home = root.join(".dotnet-home");
        fs::create_dir_all(&cli_home).expect("create isolated dotnet CLI home");
        let repository_property = format!("AcaciaRepositoryRoot={}", repository_root.display());

        // NuGet restore ignores the fixture's `AdditionalProperties`, so only a
        // global editor flag restores the Engine's editor-only Tomlyn package
        // into the isolated CLI home, as the editor's own Engine build does.
        run_dotnet_build(
            &toolchain,
            &repository_root,
            &cli_home,
            &root.join("ManagedRuntimeFixture.csproj"),
            &artifact_root,
            &[
                format!("-p:{repository_property}"),
                "-p:AcaciaEditor=true".to_owned(),
            ],
        );
        run_dotnet_build(
            &toolchain,
            &repository_root,
            &cli_home,
            &root.join("missing-export/ManagedMissingExport.csproj"),
            &artifact_root,
            &[],
        );

        let built = Self {
            root: root.to_owned(),
            toolchain,
        };
        built.write_hostfxr_marker();
        built.extract_metadata(&repository_root, &cli_home);
        for (_, relative) in PRODUCER_FILES {
            built.assert_regular_file(relative);
        }
        built
    }

    pub(super) fn assembly(&self) -> PathBuf {
        self.root.join(ASSEMBLY_RELATIVE)
    }

    pub(super) fn engine(&self) -> PathBuf {
        self.root.join(ENGINE_RELATIVE)
    }

    pub(super) fn runtime_config(&self) -> PathBuf {
        self.root.join(RUNTIME_CONFIG_RELATIVE)
    }

    pub(super) fn scripts_dir(&self) -> PathBuf {
        self.root.join(SCRIPTS_RELATIVE)
    }

    pub(super) fn missing_export_assembly(&self) -> PathBuf {
        self.root.join(MISSING_EXPORT_RELATIVE)
    }

    pub(super) fn field_map(&self) -> PathBuf {
        self.root.join(FIELD_MAP_RELATIVE)
    }

    pub(super) fn producer(&self) -> ManagedProducerArtifact {
        ManagedProducerArtifact {
            dotnet: external_file(&self.toolchain.dotnet),
            sdk_version: self.toolchain.sdk_version.clone(),
            sdk_path: path_text(&self.toolchain.sdk_path),
            hostfxr_version: self.toolchain.hostfxr_version.clone(),
            runtime_version: self.toolchain.runtime_version.clone(),
            runtime_path: path_text(&self.toolchain.runtime_path),
            toolchain_files: self
                .toolchain
                .files
                .iter()
                .map(|path| external_file(path))
                .collect(),
            files: PRODUCER_FILES
                .iter()
                .map(|(role, relative)| self.producer_file(role, relative))
                .collect(),
        }
    }

    fn extract_metadata(&self, repository_root: &Path, cli_home: &Path) {
        let metadata = self.root.join(ARTIFACT_ROOT).join("metadata");
        let rust_output = metadata.join("rust");
        let binary_output = self.scripts_dir();
        fs::create_dir_all(&rust_output).expect("create managed metadata Rust directory");
        let weaver = self
            .root
            .join("managed-artifacts/bin/Acacia.Weaver/release/Acacia.Weaver.dll");
        let mut command = Command::new(&self.toolchain.dotnet);
        command
            .arg(&weaver)
            .args(["--metadata", "--assembly"])
            .arg(self.assembly())
            .arg("--rust-output-dir")
            .arg(&rust_output)
            .arg("--binary-output-dir")
            .arg(&binary_output);
        configure_dotnet_command(&mut command, &self.toolchain, repository_root, cli_home);
        require_success(
            command
                .output()
                .expect("spawn managed fixture metadata extraction"),
            "managed metadata extraction",
        );
    }

    fn write_hostfxr_marker(&self) {
        let marker = self
            .scripts_dir()
            .join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE);
        let hostfxr = self
            .toolchain
            .hostfxr
            .to_str()
            .expect("managed fixture hostfxr path must be UTF-8");
        fs::write(&marker, format!("{hostfxr}\n"))
            .unwrap_or_else(|error| panic!("write hostfxr marker {}: {error}", marker.display()));
    }

    fn producer_file(&self, role: &str, relative: &str) -> ManagedProducerFileArtifact {
        let absolute = self.root.join(relative);
        let bytes = fs::read(&absolute).expect("read managed producer artifact");
        ManagedProducerFileArtifact {
            role: role.to_owned(),
            path: relative.to_owned(),
            byte_length: bytes.len() as u64,
            digest: EvidenceDigest::from_bytes(&bytes),
        }
    }

    fn assert_regular_file(&self, relative: &str) {
        let path = self.root.join(relative);
        let metadata = fs::symlink_metadata(&path)
            .unwrap_or_else(|error| panic!("inspect managed artifact {}: {error}", path.display()));
        assert!(
            metadata.is_file() && !metadata.file_type().is_symlink(),
            "managed artifact must be a regular file: {}",
            path.display()
        );
    }
}

struct DotnetToolchain {
    dotnet: PathBuf,
    sdk_version: String,
    sdk_path: PathBuf,
    hostfxr: PathBuf,
    hostfxr_version: String,
    runtime_version: String,
    runtime_path: PathBuf,
    files: Vec<PathBuf>,
}

impl DotnetToolchain {
    fn probe(repository_root: &Path) -> Self {
        let dotnet = resolve_dotnet();
        let sdk_version = command_text(&dotnet, repository_root, &["--version"]);
        let sdk_listing = command_text(&dotnet, repository_root, &["--list-sdks"]);
        let sdk_base = sdk_listing
            .lines()
            .find_map(|line| parse_sdk_line(line, &sdk_version))
            .unwrap_or_else(|| panic!("dotnet SDK {sdk_version} is absent from --list-sdks"));
        let dotnet_root = sdk_base.parent().unwrap_or_else(|| {
            panic!(
                "dotnet SDK listing path {} has no parent directory",
                sdk_base.display()
            )
        });
        let sdk_path = sdk_base
            .join(&sdk_version)
            .canonicalize()
            .unwrap_or_else(|error| {
                panic!(
                    "canonicalize selected dotnet SDK {}: {error}",
                    sdk_base.join(&sdk_version).display()
                )
            });
        let hostfxr = acacia_script_cs::hosting::hostfxr::discover_hostfxr_in(dotnet_root)
            .unwrap_or_else(|error| {
                panic!(
                    "discover hostfxr in dotnet root {}: {error}",
                    dotnet_root.display()
                )
            })
            .canonicalize()
            .expect("canonicalize hostfxr for managed fixture provenance");
        let hostfxr_version = hostfxr
            .parent()
            .and_then(Path::file_name)
            .and_then(|version| version.to_str())
            .expect("hostfxr provenance version")
            .to_owned();
        let runtime_listing = command_text(&dotnet, repository_root, &["--list-runtimes"]);
        let sdk_major = sdk_version
            .split('.')
            .next()
            .expect("dotnet SDK major version");
        let (runtime_version, runtime_base) = select_coreclr_runtime(&runtime_listing, sdk_major);
        let runtime_path = runtime_base
            .join(&runtime_version)
            .canonicalize()
            .unwrap_or_else(|error| {
                panic!(
                    "canonicalize selected CoreCLR runtime {}: {error}",
                    runtime_base.join(&runtime_version).display()
                )
            });
        let files = [
            sdk_path.join("dotnet.dll"),
            sdk_path.join("MSBuild.dll"),
            sdk_path.join("Roslyn/bincore/csc.dll"),
            hostfxr.clone(),
            runtime_path.join(coreclr_library_name()),
            runtime_path.join("System.Private.CoreLib.dll"),
        ]
        .into_iter()
        .map(|path| {
            path.canonicalize().unwrap_or_else(|error| {
                panic!("canonicalize dotnet SDK anchor {}: {error}", path.display())
            })
        })
        .collect();
        Self {
            dotnet,
            sdk_version,
            sdk_path,
            hostfxr,
            hostfxr_version,
            runtime_version,
            runtime_path,
            files,
        }
    }
}

fn run_dotnet_build(
    toolchain: &DotnetToolchain,
    repository_root: &Path,
    cli_home: &Path,
    project: &Path,
    artifact_root: &Path,
    extra: &[String],
) {
    let mut command = Command::new(&toolchain.dotnet);
    command
        .arg("build")
        .arg(project)
        .args(["-c", "Release", "--nologo", "--disable-build-servers"])
        .arg("--artifacts-path")
        .arg(artifact_root)
        .args(["-m:1", "-nr:false"])
        .args(["-p:BuildInParallel=false", "-p:UseSharedCompilation=false"])
        .args(extra);
    configure_dotnet_command(&mut command, toolchain, repository_root, cli_home);
    require_success(
        command.output().expect("spawn managed acceptance build"),
        &format!("managed build {}", project.display()),
    );
}

fn configure_dotnet_command(
    command: &mut Command,
    toolchain: &DotnetToolchain,
    repository_root: &Path,
    cli_home: &Path,
) {
    let mut paths = vec![
        toolchain
            .dotnet
            .parent()
            .expect("dotnet executable has a parent")
            .to_owned(),
    ];
    paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    command
        .current_dir(repository_root)
        .env(
            "PATH",
            env::join_paths(paths).expect("join exact dotnet PATH"),
        )
        .env("DOTNET_HOST_PATH", &toolchain.dotnet)
        .env("DOTNET_CLI_HOME", cli_home)
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .env("DOTNET_NOLOGO", "1")
        .env("MSBUILDDISABLENODEREUSE", "1");
}

fn resolve_dotnet() -> PathBuf {
    if let Some(configured) = env::var_os("DOTNET_HOST_PATH") {
        return canonical_regular_file(PathBuf::from(configured), "DOTNET_HOST_PATH");
    }
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .map(|directory| directory.join("dotnet"))
        .find(|candidate| candidate.is_file())
        .map(|path| canonical_regular_file(path, "dotnet executable"))
        .expect("dotnet executable is unavailable")
}

fn canonical_regular_file(path: PathBuf, label: &str) -> PathBuf {
    let path = path
        .canonicalize()
        .unwrap_or_else(|error| panic!("canonicalize {label} {}: {error}", path.display()));
    let metadata =
        fs::symlink_metadata(&path).unwrap_or_else(|error| panic!("inspect {label}: {error}"));
    assert!(metadata.is_file(), "{label} must be a regular file");
    path
}

fn command_text(dotnet: &Path, repository_root: &Path, args: &[&str]) -> String {
    let output = Command::new(dotnet)
        .args(args)
        .current_dir(repository_root)
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .env("DOTNET_NOLOGO", "1")
        .output()
        .unwrap_or_else(|error| panic!("run {} {}: {error}", dotnet.display(), args.join(" ")));
    require_success(output, &format!("dotnet {}", args.join(" ")))
}

fn require_success(output: Output, label: &str) -> String {
    assert!(
        output.status.success(),
        "{label} failed with {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    String::from_utf8(output.stdout)
        .unwrap_or_else(|error| panic!("{label} stdout is not UTF-8: {error}"))
        .trim()
        .to_owned()
}

fn parse_sdk_line(line: &str, expected_version: &str) -> Option<PathBuf> {
    let suffix = line.strip_prefix(expected_version)?.trim();
    let base = suffix.strip_prefix('[')?.strip_suffix(']')?;
    Some(PathBuf::from(base))
}

fn select_coreclr_runtime(listing: &str, sdk_major: &str) -> (String, PathBuf) {
    listing
        .lines()
        .filter_map(parse_coreclr_runtime_line)
        .filter(|(version, _)| version.split('.').next() == Some(sdk_major))
        .max_by_key(|(version, _)| numeric_version_key(version))
        .unwrap_or_else(|| {
            panic!("Microsoft.NETCore.App runtime matching SDK major {sdk_major} is unavailable")
        })
}

fn parse_coreclr_runtime_line(line: &str) -> Option<(String, PathBuf)> {
    let suffix = line.strip_prefix("Microsoft.NETCore.App ")?;
    let (version, bracketed) = suffix.split_once(' ')?;
    let base = bracketed.strip_prefix('[')?.strip_suffix(']')?;
    Some((version.to_owned(), PathBuf::from(base)))
}

fn numeric_version_key(version: &str) -> Vec<u64> {
    version
        .split('.')
        .map(|part| {
            part.parse::<u64>()
                .unwrap_or_else(|_| panic!("CoreCLR runtime version is not numeric: {version}"))
        })
        .collect()
}

const fn coreclr_library_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "coreclr.dll"
    }
    #[cfg(target_os = "macos")]
    {
        "libcoreclr.dylib"
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        "libcoreclr.so"
    }
}

fn external_file(path: &Path) -> ManagedExternalFileArtifact {
    let bytes = fs::read(path)
        .unwrap_or_else(|error| panic!("read external managed tool {}: {error}", path.display()));
    ManagedExternalFileArtifact {
        path: path_text(path),
        byte_length: bytes.len() as u64,
        digest: EvidenceDigest::from_bytes(&bytes),
    }
}

fn path_text(path: &Path) -> String {
    path.to_str()
        .unwrap_or_else(|| panic!("managed provenance path is not UTF-8: {}", path.display()))
        .to_owned()
}

pub(super) struct ScopedEnvironment {
    name: &'static str,
    previous: Option<OsString>,
}

impl ScopedEnvironment {
    pub(super) fn set(name: &'static str, value: &OsStr) -> Self {
        let previous = env::var_os(name);
        // FIXME: Audit that the environment access only happens in single-threaded code.
        unsafe { env::set_var(name, value) };
        Self { name, previous }
    }
}

impl Drop for ScopedEnvironment {
    fn drop(&mut self) {
        if let Some(previous) = &self.previous {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { env::set_var(self.name, previous) };
        } else {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { env::remove_var(self.name) };
        }
    }
}

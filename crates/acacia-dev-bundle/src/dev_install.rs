use std::{
    env,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

use crate::{build_bundle, host_target_platform};

#[path = "dev_install/copy.rs"]
mod copy;
#[path = "dev_install/links.rs"]
mod links;
#[path = "dev_install/receipt.rs"]
mod receipt;
#[path = "dev_install/state.rs"]
mod state;

use receipt::{read_install_receipt, INSTALL_RECEIPT_FILE};
use state::{install_staged_bundle, uninstall_recorded_locked};

#[cfg(test)]
use state::uninstall_recorded;

const INSTALL_LOCK_FILE: &str = ".dev-install.lock";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum InstallPlatform {
    Fedora,
    MacOs,
    SteamOs,
    Ubuntu,
}

impl InstallPlatform {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "fedora" => Ok(Self::Fedora),
            "macos" => Ok(Self::MacOs),
            "steamos" => Ok(Self::SteamOs),
            "ubuntu" => Ok(Self::Ubuntu),
            other => Err(format!(
                "unknown target platform '{other}'; expected fedora, steamos, ubuntu, or macos"
            )),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Fedora => "fedora",
            Self::MacOs => "macos",
            Self::SteamOs => "steamos",
            Self::Ubuntu => "ubuntu",
        }
    }

    fn is_macos(self) -> bool {
        self == Self::MacOs
    }
}

#[derive(Debug, Eq, PartialEq)]
struct InstallOptions {
    selector: String,
    prefix: Option<PathBuf>,
    target_platform: Option<InstallPlatform>,
    build_args: Vec<String>,
    help: bool,
}

impl InstallOptions {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut selector = None;
        let mut prefix = None;
        let mut target_platform = None;
        let mut build_flags = Vec::new();
        let mut help = false;
        let mut index = 0;

        while index < args.len() {
            let arg = &args[index];
            match arg.as_str() {
                "-h" | "--help" => help = true,
                "--" => {}
                "--prefix" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--prefix requires a value".to_string())?;
                    prefix = Some(parse_prefix(value)?);
                }
                value if value.starts_with("--prefix=") => {
                    prefix = Some(parse_prefix(&value["--prefix=".len()..])?);
                }
                "--target-platform" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--target-platform requires a value".to_string())?;
                    let platform = InstallPlatform::parse(value)?;
                    target_platform = Some(platform);
                    build_flags.push("--target-platform".to_string());
                    build_flags.push(value.clone());
                }
                value if value.starts_with("--target-platform=") => {
                    let platform = InstallPlatform::parse(&value["--target-platform=".len()..])?;
                    target_platform = Some(platform);
                    build_flags.push(value.to_string());
                }
                "--clean" | "--release" => build_flags.push(arg.clone()),
                value if value.starts_with('-') => {
                    return Err(format!("unknown install option '{value}'"));
                }
                value => {
                    if selector.replace(value.to_string()).is_some() {
                        return Err(format!("unexpected install argument '{value}'"));
                    }
                }
            }
            index += 1;
        }

        if help {
            return Ok(Self {
                selector: selector.unwrap_or_default(),
                prefix,
                target_platform,
                build_args: build_flags,
                help,
            });
        }

        let selector = selector.ok_or_else(|| "install requires a build selector".to_string())?;
        let mut build_args = Vec::with_capacity(build_flags.len() + 1);
        build_args.push(selector.clone());
        build_args.extend(build_flags);

        Ok(Self {
            selector,
            prefix,
            target_platform,
            build_args,
            help,
        })
    }

    fn validate_host_target(&self, host: InstallPlatform) -> Result<(), String> {
        if let Some(target) = self.target_platform {
            if target != host {
                return Err(format!(
                    "install target '{}' does not match host platform '{}'; development installs must target the host",
                    target.id(),
                    host.id()
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Eq, PartialEq)]
struct UninstallOptions {
    prefix: Option<PathBuf>,
    help: bool,
}

impl UninstallOptions {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut prefix = None;
        let mut help = false;
        let mut index = 0;

        while index < args.len() {
            let arg = &args[index];
            match arg.as_str() {
                "-h" | "--help" => help = true,
                "--" => {}
                "--prefix" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--prefix requires a value".to_string())?;
                    prefix = Some(parse_prefix(value)?);
                }
                value if value.starts_with("--prefix=") => {
                    prefix = Some(parse_prefix(&value["--prefix=".len()..])?);
                }
                other => return Err(format!("unknown uninstall option '{other}'")),
            }
            index += 1;
        }

        Ok(Self { prefix, help })
    }
}

fn parse_prefix(value: &str) -> Result<PathBuf, String> {
    if value.is_empty() {
        return Err("--prefix cannot be empty".to_string());
    }
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return Err(format!(
            "--prefix must be an absolute path, got '{}'",
            path.display()
        ));
    }
    Ok(path)
}

fn canonicalize_available_path(path: &Path, label: &str) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err(format!(
            "{label} must be an absolute path, got '{}'",
            path.display()
        ));
    }
    let mut canonical = PathBuf::new();
    let mut unresolved = Vec::<OsString>::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => canonical.push(prefix.as_os_str()),
            Component::RootDir => canonical.push(Path::new(std::path::MAIN_SEPARATOR_STR)),
            Component::CurDir => {}
            Component::ParentDir => {
                if unresolved.pop().is_none() && !canonical.pop() {
                    return Err(format!(
                        "{label} escapes the filesystem root: {}",
                        path.display()
                    ));
                }
            }
            Component::Normal(component) => {
                if !unresolved.is_empty() {
                    unresolved.push(component.to_os_string());
                    continue;
                }
                let candidate = canonical.join(component);
                match fs::symlink_metadata(&candidate) {
                    Ok(_) => {
                        canonical = fs::canonicalize(&candidate).map_err(|err| {
                            format!("canonicalize {label} {}: {err}", candidate.display())
                        })?;
                    }
                    Err(err) if err.kind() == ErrorKind::NotFound => {
                        unresolved.push(component.to_os_string());
                    }
                    Err(err) => {
                        return Err(format!("inspect {label} {}: {err}", candidate.display()));
                    }
                }
            }
        }
    }
    for component in unresolved {
        canonical.push(component);
    }
    Ok(canonical)
}

fn validate_managed_directory(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => Ok(()),
        Ok(_) => Err(format!(
            "managed install path must be a regular directory, not a symlink or file: {}",
            path.display()
        )),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("inspect managed path {}: {err}", path.display())),
    }
}

fn validate_receipt_entry(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => Ok(()),
        Ok(_) => Err(format!(
            "development install receipt must be a regular file, not a symlink or directory: {}",
            path.display()
        )),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("inspect receipt {}: {err}", path.display())),
    }
}

#[derive(Debug)]
struct InstallLock {
    _file: fs::File,
}

impl InstallLock {
    fn acquire(prefix: &Path) -> Result<Self, String> {
        validate_stable_prefix(prefix)?;
        let share = prefix.join("share");
        let tree_root = share.join("acacia");
        validate_managed_directory(prefix)?;
        validate_managed_directory(&share)?;
        validate_managed_directory(&tree_root)?;
        validate_stable_prefix(prefix)?;
        fs::create_dir_all(&tree_root)
            .map_err(|err| format!("create {}: {err}", tree_root.display()))?;
        validate_managed_directory(prefix)?;
        validate_managed_directory(&share)?;
        validate_managed_directory(&tree_root)?;

        let lock_path = tree_root.join(INSTALL_LOCK_FILE);
        let create_lock = match fs::symlink_metadata(&lock_path) {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => false,
            Ok(_) => {
                return Err(format!(
                    "development install lock is not a regular file: {}",
                    lock_path.display()
                ));
            }
            Err(err) if err.kind() == ErrorKind::NotFound => true,
            Err(err) => return Err(format!("inspect lock {}: {err}", lock_path.display())),
        };
        let mut options = OpenOptions::new();
        options.read(true).write(true);
        if create_lock {
            options.create_new(true);
        }
        let file = options.open(&lock_path).map_err(|err| {
            format!(
                "open development install lock {}: {err}",
                lock_path.display()
            )
        })?;
        let lock_metadata = fs::symlink_metadata(&lock_path)
            .map_err(|err| format!("inspect lock {}: {err}", lock_path.display()))?;
        if !lock_metadata.is_file() || lock_metadata.file_type().is_symlink() {
            return Err(format!(
                "development install lock is not a regular file: {}",
                lock_path.display()
            ));
        }
        file.try_lock().map_err(|err| {
            format!(
                "another Acacia development install operation owns {}: {err}",
                lock_path.display()
            )
        })?;
        Ok(Self { _file: file })
    }
}

fn validate_stable_prefix(prefix: &Path) -> Result<(), String> {
    let resolved = canonicalize_available_path(prefix, "install prefix")?;
    if resolved != prefix {
        return Err(format!(
            "install prefix changed while preparing the operation: {} now resolves to {}",
            prefix.display(),
            resolved.display()
        ));
    }
    Ok(())
}

#[derive(Debug)]
struct InstallBase {
    prefix: PathBuf,
}

impl InstallBase {
    fn resolve(prefix: Option<&Path>, home: Option<&Path>) -> Result<Self, String> {
        let prefix = match prefix {
            Some(prefix) => canonicalize_available_path(prefix, "--prefix")?,
            None => {
                let home = canonicalize_available_path(
                    home.ok_or_else(|| "HOME is not set; pass --prefix explicitly".to_string())?,
                    "HOME",
                )?;
                canonicalize_available_path(&home.join(".local"), "default install prefix")?
            }
        };
        Ok(Self { prefix })
    }

    fn locations(&self, platform: InstallPlatform) -> Result<InstallLocations, String> {
        let tree_root = self.prefix.join("share/acacia");
        let app_dir = platform
            .is_macos()
            .then(|| self.prefix.join("Applications/Acacia.app"));
        Ok(InstallLocations {
            prefix: self.prefix.clone(),
            bin_dir: self.prefix.join("bin"),
            tree_dir: tree_root.join(format!("acacia-{}", platform.id())),
            receipt_path: tree_root.join(INSTALL_RECEIPT_FILE),
            tree_root,
            app_dir,
        })
    }

    fn receipt_path(&self) -> PathBuf {
        self.prefix.join("share/acacia").join(INSTALL_RECEIPT_FILE)
    }

    fn validate_receipt_path(&self) -> Result<(), String> {
        validate_managed_directory(&self.prefix)?;
        validate_managed_directory(&self.prefix.join("share"))?;
        validate_managed_directory(&self.prefix.join("share/acacia"))?;
        validate_receipt_entry(&self.receipt_path())
    }
}

#[derive(Debug)]
struct InstallLocations {
    prefix: PathBuf,
    bin_dir: PathBuf,
    tree_root: PathBuf,
    tree_dir: PathBuf,
    app_dir: Option<PathBuf>,
    receipt_path: PathBuf,
}

impl InstallLocations {
    fn validate_managed_paths(&self) -> Result<(), String> {
        validate_managed_directory(&self.prefix)?;
        validate_managed_directory(&self.bin_dir)?;
        validate_managed_directory(&self.prefix.join("share"))?;
        validate_managed_directory(&self.tree_root)?;
        validate_receipt_entry(&self.receipt_path)?;
        if let Some(app_root) = self.app_dir.as_deref().and_then(Path::parent) {
            validate_managed_directory(app_root)?;
        }
        Ok(())
    }

    #[cfg(test)]
    fn resolve(
        platform: InstallPlatform,
        prefix: Option<&Path>,
        home: Option<&Path>,
    ) -> Result<Self, String> {
        InstallBase::resolve(prefix, home)?.locations(platform)
    }
}

pub fn cmd_install(args: Vec<String>) -> Result<(), String> {
    let options = InstallOptions::parse(args)?;
    if options.help {
        print_install_help();
        return Ok(());
    }

    let host = InstallPlatform::parse(host_target_platform()?)?;
    options.validate_host_target(host)?;
    let initial_base = current_base(options.prefix.as_deref())?;
    initial_base.locations(host)?.validate_managed_paths()?;
    let output = build_bundle(options.build_args)?;
    let base = current_base(options.prefix.as_deref())?;
    if base.prefix != initial_base.prefix {
        return Err(format!(
            "install prefix changed during the build: {} became {}",
            initial_base.prefix.display(),
            base.prefix.display()
        ));
    }
    let locations = base.locations(host)?;
    let installed = install_staged_bundle(&output.bundle_path, host, &locations)?;

    println!("installed {}", installed.display());
    println!("linked commands in {}", locations.bin_dir.display());
    Ok(())
}

pub fn cmd_uninstall(args: Vec<String>) -> Result<(), String> {
    let options = UninstallOptions::parse(args)?;
    if options.help {
        print_uninstall_help();
        return Ok(());
    }

    let base = current_base(options.prefix.as_deref())?;
    base.validate_receipt_path()?;
    let _lock = InstallLock::acquire(&base.prefix)?;
    let receipt = read_install_receipt(&base.receipt_path())?;
    let platform = receipt.platform();
    let locations = base.locations(platform)?;
    locations.validate_managed_paths()?;
    uninstall_recorded_locked(&receipt, &locations)?;
    println!(
        "uninstalled Acacia development bundle for {}",
        platform.id()
    );
    Ok(())
}

fn current_base(prefix: Option<&Path>) -> Result<InstallBase, String> {
    let home = env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    InstallBase::resolve(prefix, home.as_deref())
}

fn print_install_help() {
    println!("Usage: just install <selector> [-- <options>]");
    println!();
    println!("Build and install an Acacia development bundle for the host platform.");
    println!();
    println!("Options:");
    println!("  --prefix <absolute-path>      Install under a custom prefix.");
    println!("  --target-platform <platform>  Must match the detected host platform.");
    println!("  --clean                       Clean selected build artifacts first.");
    println!("  --release                     Build and install release artifacts.");
    println!("  -h, --help                    Show this help.");
}

fn print_uninstall_help() {
    println!("Usage: just uninstall [-- <options>]");
    println!();
    println!("Remove the recorded Acacia development installation.");
    println!();
    println!("Options:");
    println!("  --prefix <absolute-path>  Remove an installation under a custom prefix.");
    println!("  -h, --help                Show this help.");
}

#[cfg(test)]
#[path = "dev_install/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "dev_install/security_tests.rs"]
mod security_tests;

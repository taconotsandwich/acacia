#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum BundleProfile {
    Desktop,
    Headless,
}

impl BundleProfile {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "desktop" => Ok(Self::Desktop),
            "headless" => Ok(Self::Headless),
            other => Err(format!(
                "unknown bundle profile '{other}'; expected desktop or headless"
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DesktopTargetPlatform {
    Fedora,
    MacOs,
    SteamOs,
    Ubuntu,
}

impl DesktopTargetPlatform {
    pub(super) fn parse(value: &str) -> Result<Self, String> {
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

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Fedora => "fedora",
            Self::MacOs => "macos",
            Self::SteamOs => "steamos",
            Self::Ubuntu => "ubuntu",
        }
    }

    pub(super) fn is_linux(self) -> bool {
        matches!(self, Self::Fedora | Self::SteamOs | Self::Ubuntu)
    }
}

#[derive(Debug)]
pub(super) struct BuildBundleOptions {
    pub(super) clean: bool,
    pub(super) release: bool,
    pub(super) engine_packages: String,
    pub(super) bundle_profile: BundleProfile,
    pub(super) target_platform: Option<DesktopTargetPlatform>,
    pub(super) help: bool,
}

impl Default for BuildBundleOptions {
    fn default() -> Self {
        Self {
            clean: false,
            release: false,
            engine_packages: "full".to_string(),
            bundle_profile: BundleProfile::Desktop,
            target_platform: None,
            help: false,
        }
    }
}

impl BuildBundleOptions {
    pub(super) fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut index = 0;
        while index < args.len() {
            let arg = &args[index];
            match arg.as_str() {
                "--clean" => options.clean = true,
                "--release" => options.release = true,
                "-h" | "--help" | "help" => options.help = true,
                "--bundle-profile" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--bundle-profile requires a value".to_string())?;
                    options.bundle_profile = BundleProfile::parse(value)?;
                }
                value if value.starts_with("--bundle-profile=") => {
                    options.bundle_profile =
                        BundleProfile::parse(&value["--bundle-profile=".len()..])?;
                }
                "--target-platform" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--target-platform requires a value".to_string())?;
                    options.target_platform = Some(DesktopTargetPlatform::parse(value)?);
                }
                value if value.starts_with("--target-platform=") => {
                    options.target_platform = Some(DesktopTargetPlatform::parse(
                        &value["--target-platform=".len()..],
                    )?);
                }
                "--engine-packages" => {
                    index += 1;
                    options.engine_packages = args
                        .get(index)
                        .ok_or_else(|| "--engine-packages requires a value".to_string())?
                        .clone();
                }
                value if value.starts_with("--engine-packages=") => {
                    options.engine_packages = value["--engine-packages=".len()..].to_string();
                }
                other => return Err(format!("unknown build-bundle option '{other}'")),
            }
            index += 1;
        }
        Ok(options)
    }
}

pub(super) fn print_build_bundle_help() {
    println!("Usage: just build <platform> [profile] [options]");
    println!();
    println!("Builds Acacia desktop or headless CLI bundles.");
    println!(
        "desktop: launcher + editor + CLI for Fedora, Ubuntu, SteamOS, or Apple Silicon macOS."
    );
    println!("headless: build-only CLI staged at target/dev-bundle/acacia-headless.");
    println!("desktop macOS stages target/dev-app/acacia.app. Desktop Linux stages target/dev-bundle/acacia.");
    println!();
    println!("Options:");
    println!("  --clean                         Clean bundle build artifacts before building.");
    println!("  --release                       Build release artifacts.");
    println!("  --bundle-profile <profile>      desktop (default) or headless.");
    println!("  --target-platform <platform>    fedora, steamos, ubuntu, or macos. Required for desktop.");
    println!("  --engine-packages <selection>   Editor package profile or comma-separated package ids. Defaults to full.");
    println!("  -h, --help                      Show this help.");
}

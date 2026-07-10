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
    pub(super) engine_profile: String,
    pub(super) target_platform: Option<DesktopTargetPlatform>,
    pub(super) package: bool,
    pub(super) signing_identity: Option<String>,
    pub(super) notarize_profile: Option<String>,
    pub(super) help: bool,
}

impl Default for BuildBundleOptions {
    fn default() -> Self {
        Self {
            clean: false,
            release: false,
            engine_profile: "full".to_string(),
            target_platform: None,
            package: false,
            signing_identity: None,
            notarize_profile: None,
            help: false,
        }
    }
}

impl BuildBundleOptions {
    /// The codesign identity to sign the packaged macOS bundle with. When no
    /// `--signing-identity` is given, packaging falls back to ad-hoc signing
    /// (`-`), a fully exercised path that needs no Developer ID.
    pub(super) fn signing_identity(&self) -> &str {
        self.signing_identity.as_deref().unwrap_or("-")
    }

    pub(super) fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut index = 0;
        while index < args.len() {
            let arg = &args[index];
            match arg.as_str() {
                "--clean" => options.clean = true,
                "--release" => options.release = true,
                "--package" => options.package = true,
                "-h" | "--help" | "help" => options.help = true,
                "--signing-identity" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--signing-identity requires a value".to_string())?;
                    options.signing_identity = Some(value.clone());
                }
                value if value.starts_with("--signing-identity=") => {
                    options.signing_identity =
                        Some(value["--signing-identity=".len()..].to_string());
                }
                "--notarize-profile" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--notarize-profile requires a value".to_string())?;
                    options.notarize_profile = Some(value.clone());
                }
                value if value.starts_with("--notarize-profile=") => {
                    options.notarize_profile =
                        Some(value["--notarize-profile=".len()..].to_string());
                }
                "--engine-profile" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--engine-profile requires a value".to_string())?;
                    options.engine_profile = value.clone();
                }
                value if value.starts_with("--engine-profile=") => {
                    options.engine_profile = value["--engine-profile=".len()..].to_string();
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
                other => return Err(format!("unknown build-bundle option '{other}'")),
            }
            index += 1;
        }
        if options.package {
            options.release = true;
        }
        Ok(options)
    }
}

pub(super) fn print_build_bundle_help() {
    println!("Usage: just build-profile <profile> [options]");
    println!();
    println!("Builds the Acacia bundle artifacts required by the selected package profile.");
    println!("Profiles select packages; packages contribute CLI, managed, launcher, or editor-shell artifacts.");
    println!("The CLI toolchain is always staged; the acacia-editor package adds the editor and launcher.");
    println!("Headed macOS bundles stage target/dev-app/acacia.app.");
    println!("Other bundles stage target/dev-bundle/acacia-<platform>.");
    println!();
    println!("Profiles:");
    println!("  full        Default. Full editor plus every optional package (headed bundle).");
    println!(
        "  headless    Full engine toolchain without the editor: CLI-only bundle for servers/CI."
    );
    println!("  core        Minimal engine core (CLI-only).");
    println!("  2d, 3d      Dimension-focused editor bundles.");
    println!("  editor-core Editor UI plus core.");
    println!();
    println!("Options:");
    println!("  --clean                         Clean bundle build artifacts before building.");
    println!("  --release                       Build release artifacts (implied by --package).");
    println!("  --target-platform <platform>    fedora, steamos, ubuntu, or macos. Required.");
    println!("  --engine-profile <profile>      Built-in profile id or TOML profile path. Defaults to full.");
    println!();
    println!("Packaging (staging-only by default):");
    println!(
        "  --package                       Build release artifacts, then produce the distributable:"
    );
    println!(
        "                                  a signed .app in a DMG on macOS, a .tar.gz elsewhere."
    );
    println!("                                  Headless macOS packaging is not supported.");
    println!("  --signing-identity <id>         codesign identity for a headed macOS package.");
    println!("                                  Defaults to ad-hoc signing (-) when omitted.");
    println!("  --notarize-profile <profile>    notarytool keychain profile. When set, the DMG is");
    println!(
        "                                  submitted for notarization and stapled; requires a"
    );
    println!("                                  non-ad-hoc signing identity.");
    println!("  -h, --help                      Show this help.");
}

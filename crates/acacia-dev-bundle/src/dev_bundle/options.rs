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

#[derive(Debug, Default)]
pub(super) struct BuildBundleOptions {
    pub(super) clean: bool,
    pub(super) release: bool,
    pub(super) selector: String,
    pub(super) target_platform: Option<DesktopTargetPlatform>,
    pub(super) package: bool,
    pub(super) signing_identity: Option<String>,
    pub(super) notarize_profile: Option<String>,
    pub(super) help: bool,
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
        let mut selector = None;
        let mut index = 0;
        while index < args.len() {
            let arg = &args[index];
            match arg.as_str() {
                "--clean" => options.clean = true,
                "--release" => options.release = true,
                "--package" => options.package = true,
                "--" => {}
                "-h" | "--help" => options.help = true,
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
                other if other.starts_with('-') => {
                    return Err(format!("unknown build option '{other}'"));
                }
                other => {
                    if selector.replace(other.to_string()).is_some() {
                        return Err(format!(
                            "build accepts exactly one selector; unexpected '{other}'"
                        ));
                    }
                }
            }
            index += 1;
        }
        if !options.help {
            options.selector = selector.ok_or_else(|| {
                "missing build selector; usage: just build <profile-or-package> [-- <options>]"
                    .to_string()
            })?;
        } else if let Some(selector) = selector {
            options.selector = selector;
        }
        if options.package {
            options.release = true;
        }
        Ok(options)
    }
}

pub(super) fn print_build_bundle_help() {
    println!("Usage: just build <profile-or-package> [-- <options>]");
    println!();
    println!("Resolves an exact profile first, then an exact engine package.");
    println!("Short package selectors are normalized with the canonical acacia- prefix.");
    println!("Package builds include only the package's transitive dependency closure.");
    println!("Packages contribute CLI, managed, launcher, or editor-shell artifacts.");
    println!("The CLI toolchain is always staged; the acacia-editor package adds the editor and launcher.");
    println!("Headed macOS bundles stage target/dev-app/acacia.app.");
    println!("Other bundles stage target/dev-bundle/acacia-<platform>.");
    println!();
    println!("Profiles:");
    println!("  full        Full editor plus every optional package (headed bundle).");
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
    println!("  --target-platform <platform>    fedora, steamos, ubuntu, or macos.");
    println!("                                  Defaults to the detected host platform.");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_exactly_one_selector() {
        let err = BuildBundleOptions::parse(Vec::new()).unwrap_err();

        assert!(err.contains("missing build selector"));
    }

    #[test]
    fn rejects_multiple_selectors_with_public_command_name() {
        let err =
            BuildBundleOptions::parse(vec!["full".to_string(), "ui".to_string()]).unwrap_err();

        assert!(err.contains("build accepts exactly one selector"));
        assert!(!err.contains("build-bundle"));
    }

    #[test]
    fn parses_selector_release_and_clean() {
        let options = BuildBundleOptions::parse(vec![
            "full".to_string(),
            "--release".to_string(),
            "--clean".to_string(),
        ])
        .unwrap();

        assert!(options.clean);
        assert!(options.release);
        assert_eq!(options.selector, "full");
        assert_eq!(options.target_platform, None);
        assert!(!options.help);
    }

    #[test]
    fn accepts_just_option_separator() {
        let options = BuildBundleOptions::parse(vec![
            "ui".to_string(),
            "--".to_string(),
            "--release".to_string(),
        ])
        .unwrap();

        assert_eq!(options.selector, "ui");
        assert!(options.release);
    }

    #[test]
    fn help_is_a_build_selector_not_a_positional_help_alias() {
        let options = BuildBundleOptions::parse(vec!["help".to_string()]).unwrap();

        assert_eq!(options.selector, "help");
        assert!(!options.help);
    }

    #[test]
    fn parses_target_platform() {
        let options = BuildBundleOptions::parse(vec![
            "ui".to_string(),
            "--target-platform=steamos".to_string(),
        ])
        .unwrap();

        assert_eq!(
            options.target_platform,
            Some(DesktopTargetPlatform::SteamOs)
        );
    }

    #[test]
    fn defaults_to_staging_without_packaging() {
        let options = BuildBundleOptions::parse(vec!["full".to_string()]).unwrap();

        assert!(!options.package);
        assert_eq!(options.signing_identity, None);
        assert_eq!(options.notarize_profile, None);
        assert_eq!(options.signing_identity(), "-");
    }

    #[test]
    fn parses_packaging_flags() {
        let options = BuildBundleOptions::parse(vec![
            "full".to_string(),
            "--package".to_string(),
            "--signing-identity".to_string(),
            "Developer ID Application: Acacia".to_string(),
            "--notarize-profile=acacia-notary".to_string(),
        ])
        .unwrap();

        assert!(options.package);
        assert!(options.release);
        assert_eq!(
            options.signing_identity(),
            "Developer ID Application: Acacia"
        );
        assert_eq!(options.notarize_profile.as_deref(), Some("acacia-notary"));
    }

    #[test]
    fn rejects_removed_engine_profile_flag() {
        let err = BuildBundleOptions::parse(vec!["--engine-profile=full".to_string()]).unwrap_err();

        assert!(err.contains("unknown build option"));
    }

    #[test]
    fn rejects_unknown_target_platform() {
        let err =
            BuildBundleOptions::parse(vec!["--target-platform".to_string(), "arch".to_string()])
                .unwrap_err();

        assert!(err.contains("unknown target platform"));
    }
}

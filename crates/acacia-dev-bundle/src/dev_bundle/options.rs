use clap::Parser;

use crate::{
    arguments::{parse_clap, prepare_clap_args},
    target_platform::TargetPlatform,
};

const VALUE_OPTIONS: &[&str] = &[
    "--signing-identity",
    "--notarize-profile",
    "--target-platform",
];

#[derive(Debug, Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    args_override_self = true,
    color = clap::ColorChoice::Never
)]
struct BuildBundleArgs {
    #[arg(long)]
    clean: bool,
    #[arg(long)]
    release: bool,
    #[arg(long)]
    package: bool,
    #[arg(long, value_parser = TargetPlatform::parse)]
    target_platform: Option<TargetPlatform>,
    #[arg(long)]
    signing_identity: Option<String>,
    #[arg(long)]
    notarize_profile: Option<String>,
    #[arg(long)]
    help: bool,
    #[arg(value_name = "SELECTOR")]
    selectors: Vec<String>,
}

#[derive(Debug)]
pub(super) struct BuildBundleOptions {
    pub(super) clean: bool,
    pub(super) release: bool,
    pub(super) selector: String,
    pub(super) target_platform: Option<TargetPlatform>,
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
        let clap_args = prepare_clap_args(&args, VALUE_OPTIONS);
        let parsed = parse_clap::<BuildBundleArgs>("bundle build", &clap_args)?;
        let mut selectors = parsed.selectors.into_iter();
        let selector = selectors.next();
        if let Some(unexpected) = selectors.next() {
            return Err(format!(
                "build accepts exactly one selector; unexpected '{unexpected}'"
            ));
        }
        let selector = if !parsed.help {
            selector.ok_or_else(|| {
                "missing build selector; usage: just bundle build <profile-or-package> [-- <options>]"
                    .to_string()
            })?
        } else {
            selector.unwrap_or_default()
        };
        Ok(Self {
            clean: parsed.clean,
            release: parsed.release || parsed.package,
            selector,
            target_platform: parsed.target_platform,
            package: parsed.package,
            signing_identity: parsed.signing_identity,
            notarize_profile: parsed.notarize_profile,
            help: parsed.help,
        })
    }
}

pub(super) fn print_build_bundle_help() {
    println!("Usage: just bundle build <profile-or-package> [-- <options>]");
    println!();
    println!("Resolves an exact profile first, then an exact engine package.");
    println!("Package selectors must use their canonical acacia- prefix.");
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

        assert_eq!(options.target_platform, Some(TargetPlatform::SteamOs));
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

        assert!(err.contains("bundle build: unexpected argument"), "{err}");
        assert!(err.contains("--engine-profile"), "{err}");
        assert!(!err.contains("Usage:"), "{err}");
    }

    #[test]
    fn rejects_lone_hyphen_as_an_option() {
        let err = BuildBundleOptions::parse(vec!["-".to_string()]).unwrap_err();

        assert!(
            err.contains("bundle build: unexpected argument '-'"),
            "{err}"
        );
    }

    #[test]
    fn rejects_unknown_target_platform() {
        let err =
            BuildBundleOptions::parse(vec!["--target-platform".to_string(), "arch".to_string()])
                .unwrap_err();

        assert!(err.contains("bundle build: invalid value"), "{err}");
        assert!(err.contains("unknown target platform"), "{err}");
    }
}

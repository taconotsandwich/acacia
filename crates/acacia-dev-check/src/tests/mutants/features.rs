use super::*;

fn command(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

fn declared<'a>(features: &[&'a str]) -> BTreeSet<&'a str> {
    features.iter().copied().collect()
}

fn names(enabled: &BTreeSet<String>) -> Vec<&str> {
    enabled.iter().map(String::as_str).collect()
}

#[test]
fn a_step_turns_on_what_its_cargo_command_names() {
    assert_eq!(
        step_features(&command(&["cargo", "test", "-p", "audio", "--locked"])),
        StepFeatures {
            all: false,
            default: true,
            listed: Vec::new()
        }
    );
    assert_eq!(
        step_features(&command(&["cargo", "test", "-p", "audio", "--all-features"])),
        StepFeatures {
            all: true,
            default: true,
            listed: Vec::new()
        }
    );
    assert_eq!(
        step_features(&command(&[
            "cargo",
            "test",
            "--no-default-features",
            "--features",
            "mesh,animation",
            "-F",
            "wav vorbis",
            "--features=editor/fixtures",
        ])),
        StepFeatures {
            all: false,
            default: false,
            listed: command(&["mesh", "animation", "wav", "vorbis", "editor/fixtures"]),
        }
    );
    // Arguments after `--` go to the test binary, not to cargo.
    assert_eq!(
        step_features(&command(&["cargo", "test", "--", "--all-features"])),
        StepFeatures {
            all: false,
            default: true,
            listed: Vec::new()
        }
    );
}

#[test]
fn every_feature_some_step_turns_on_is_enabled_once() {
    let steps = [
        step_features(&command(&["cargo", "test", "-p", "audio"])),
        step_features(&command(&[
            "cargo",
            "test",
            "-p",
            "audio",
            "--no-default-features",
            "--features",
            "convolution,editor/fixtures",
        ])),
        step_features(&command(&["cargo", "test", "-p", "audio", "--features", "convolution"])),
    ];
    assert_eq!(
        names(&enabled("audio", &declared(&["convolution", "default", "wav"]), &steps)),
        ["audio/convolution", "audio/default", "editor/fixtures"]
    );
}

#[test]
fn all_features_enables_each_declared_feature() {
    let steps = [step_features(&command(&["cargo", "test", "--all-features"]))];
    assert_eq!(
        names(&enabled("audio", &declared(&["convolution", "default", "wav"]), &steps)),
        ["audio/convolution", "audio/default", "audio/wav"]
    );
}

#[test]
fn a_package_without_a_default_feature_gets_none_named() {
    // cargo refuses `<package>/default` for a package that declares no
    // `default` feature.
    let steps = [step_features(&command(&["cargo", "test", "-p", "plain"]))];
    assert!(enabled("plain", &declared(&["extra"]), &steps).is_empty());
    assert_eq!(arguments(&BTreeSet::new()), ["--no-default-features"]);
}

#[test]
fn the_arguments_name_exactly_the_enabled_features() {
    let enabled = ["audio/default", "audio/wav", "helper/default"]
        .map(str::to_owned)
        .into_iter()
        .collect();
    assert_eq!(
        arguments(&enabled),
        [
            "--no-default-features",
            "--features",
            "audio/default,audio/wav,helper/default"
        ]
    );
}

use std::collections::BTreeSet;

use super::*;

// CMake variables/properties are not environment inputs. ACACIA_LOCAL_ is
// the reader's generated-name prefix; its concrete keys are below.
const CMAKE_NAMES: &[&str] = &[
    "ACACIA_LOCAL_",
    "ACACIA_LOCAL_ALL",
    "ACACIA_LOCAL_BUILD_JOBS",
    "ACACIA_LOCAL_BUILD_LOG",
    "ACACIA_LOCAL_BUILD_PATH",
    "ACACIA_LOCAL_CHECK_ONLY",
    "ACACIA_LOCAL_COMMAND_INDEX",
    "ACACIA_LOCAL_COMPILER_ENV",
    "ACACIA_LOCAL_HOST",
    "ACACIA_LOCAL_MIRROR",
    "ACACIA_LOCAL_TOOLS",
    "ACACIA_NATIVE_SOURCE_NAMES",
    "ACACIA_ROOT",
    "ACACIA_VENDOR_CACHE_ROOT",
    "ACACIA_VENDOR_CHECK_ONLY",
    "ACACIA_VENDOR_OFFLINE",
    "ACACIA_VENDOR_ROOT",
    "ACACIA_VENDOR_SOURCES",
];
// Docker build arguments and protocol output markers, never environment.
const OTHER_NAMES: &[&str] = &[
    "ACACIA_BUNDLE_BINARY",
    "ACACIA_REVISION",
    "ACACIA_BACKEND_CONFORMANCE_CLIENT",
    "ACACIA_BACKEND_CONFORMANCE_RUNTIME_CLIENT",
];

fn settings() -> BTreeMap<&'static str, &'static str> {
    BTreeMap::from([
        ("ACACIA_CONTAINER_GPU", "1"),
        ("ACACIA_HEADLESS", "0"),
        ("ACACIA_PROFILE_INTERVAL", "1"),
        ("ACACIA_REGISTRY_TLS_VERIFY", "true"),
        ("ACACIA_SERVER_BINARY", "AcaciaServer"),
    ])
}

fn grep(pattern: &str) -> String {
    let output = Command::new("git")
        .args([
            "grep",
            "-ohE",
            pattern,
            "--",
            ".config",
            "justfile",
            "containers",
        ])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn defaults_cover_every_recipe_environment_input_and_only_environment_inputs() {
    let mut expected = grep("ACACIA_[A-Z0-9_]+")
        .lines()
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    for key in CMAKE_NAMES.iter().chain(OTHER_NAMES) {
        assert!(expected.remove(*key), "stale inventory exclusion: {key}");
    }
    for suffix in ["MACOS", "LINUX", "WINDOWS"] {
        for purpose in ["PATH", "DOTNET_ROOT", "CHROME_FOR_TESTING_PATH"] {
            expected.insert(format!("ACACIA_LOCAL_{purpose}_{suffix}"));
        }
    }
    for purpose in ["PKG_CONFIG", "PKG_CONFIG_PATH"] {
        expected.insert(format!("ACACIA_LOCAL_{purpose}_MACOS"));
    }
    expected.insert("ACACIA_LOCAL_C_INCLUDE_PATH_LINUX".to_owned());
    assert_eq!(
        defaults().keys().cloned().collect::<BTreeSet<_>>(),
        expected
    );
}

#[test]
fn machine_run_and_image_values_are_declarations_that_never_override_producers() {
    let defaults = defaults();
    let settings = settings();
    for (key, value) in &settings {
        assert_eq!(
            defaults.get(*key).map(String::as_str),
            Some(*value),
            "{key}"
        );
    }
    let declarations = defaults
        .iter()
        .filter(|(key, _)| {
            let key = key.as_str();
            !settings.contains_key(key)
                && (!key.starts_with("ACACIA_LOCAL_") || key == "ACACIA_LOCAL_ROOT")
        })
        .map(|(key, value)| {
            assert!(
                value.is_empty(),
                "{key} must be supplied by its machine or per-run producer"
            );
            key.as_str()
        })
        .collect::<Vec<_>>();
    let checkout = Checkout::new();
    fs::write(
        checkout.dir.path().join("checkout/.env"),
        fs::read(root().join(".env")).unwrap(),
    )
    .unwrap();
    let mut command = checkout.shell(
        "Linux",
        r#". "$1"
acacia_read_env "$2"
shift 2
for key; do
    if printenv "$key" >/dev/null; then printf '%s\n' "$key"; fi
done
"#,
    );
    for key in &declarations {
        command.env_remove(key).arg(key);
    }
    assert_eq!(
        stdout(command),
        "",
        "an empty declaration must not become an explicit override"
    );

    let mut slot = checkout.shell("Linux", r#". "$1"
acacia_read_env "$2"
printf '%s\n' "$ACACIA_CHECK_RATIO" "$ACACIA_CHECK_SETTINGS" "$ACACIA_CHECK_JOBS" "$ACACIA_ATTEMPT" "$ACACIA_RESULTS"
"#);
    slot.env("ACACIA_CHECK_RATIO", "1:1")
        .env("ACACIA_CHECK_SETTINGS", "slot/check-4.env")
        .env("ACACIA_CHECK_JOBS", "2")
        .env("ACACIA_ATTEMPT", "unique-attempt")
        .env("ACACIA_RESULTS", "run/results");
    assert_eq!(
        stdout(slot),
        "1:1\nslot/check-4.env\n2\nunique-attempt\nrun/results\n"
    );
}

#[test]
fn standalone_inline_defaults_match_tracked_values_or_contextual_producers() {
    let defaults = defaults();
    // These names must stay empty in .env: their fallback belongs to a
    // standalone host-profile, worker, image or operation, not every run.
    let contextual = BTreeSet::from([
        ("ACACIA_ANDROID_CPUS", "4"),
        ("ACACIA_CHECK_JOBS", "1"),
        ("ACACIA_CHECK_RATIO", "1:2"),
        ("ACACIA_CI_HOST_TIMEOUT", "15"),
        ("ACACIA_CI_HOST_TIMEOUT", "30"),
        ("ACACIA_CI_HOST_TIMEOUT", "90"),
        ("ACACIA_CI_HOST_TIMEOUT", "240"),
        ("ACACIA_CONTAINER_CPUS", "8"),
        ("ACACIA_CONTAINER_MEMORY", "8g"),
        ("ACACIA_HOST_SUPERVISED", "0"),
        ("ACACIA_IMAGE_BUILD", "0"),
        ("ACACIA_INPUT", "/input"),
        ("ACACIA_RESULTS", "/results"),
        ("ACACIA_WORKSPACE", "/workspace"),
        ("ACACIA_REQUIRE_AV1_DECODE", "1"),
    ]);
    let mut observed = BTreeSet::new();
    let mut ordinary = BTreeSet::new();
    let source = grep(r"\$\{ACACIA_[A-Z0-9_]+:?-[^}]*\}");
    for expression in source.lines() {
        let expression = expression.strip_prefix("${").unwrap().trim_end_matches('}');
        let Some((key, value)) = expression
            .split_once(":-")
            .or_else(|| expression.split_once('-'))
        else {
            continue;
        };
        if value.is_empty() {
            continue;
        }
        if value.contains('$') || value.contains('"') {
            assert_eq!(
                defaults.get(key).map(String::as_str),
                Some(""),
                "dynamic {key}"
            );
        } else if contextual.contains(&(key, value)) {
            assert_eq!(
                defaults.get(key).map(String::as_str),
                Some(""),
                "contextual {key}"
            );
            observed.insert((key, value));
        } else {
            assert_eq!(defaults.get(key).map(String::as_str), Some(value), "{key}");
            ordinary.insert(key);
        }
    }
    assert_eq!(
        observed, contextual,
        "audit every standalone contextual fallback"
    );
    let settings = settings();
    let expected = settings
        .keys()
        .copied()
        .filter(|key| *key != "ACACIA_SERVER_BINARY")
        .collect();
    assert_eq!(ordinary, expected);
    let container = fs::read_to_string(root().join("containers/server/Containerfile")).unwrap();
    assert!(container.lines().any(|line| line
        == format!(
            "ENV ACACIA_SERVER_BINARY={}",
            settings["ACACIA_SERVER_BINARY"]
        )));
}

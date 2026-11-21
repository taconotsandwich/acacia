//! Shared harness for the browser audio steps: the two cpal web hosts, the
//! fixture builds and the locked wasm-bindgen they are bound with.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const WASM_BINDGEN_PATH: &str = "ACACIA_ACCEPTANCE_WASM_BINDGEN_PATH";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Host {
    AudioWorklet,
    WebAudio,
}

impl Host {
    /// The browser output path under test.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::AudioWorklet => "audioworklet",
            Self::WebAudio => "webaudio",
        }
    }

    /// The query that makes `fixture.js` import this host's package.
    pub(crate) fn query(self) -> &'static str {
        match self {
            Self::AudioWorklet => "?worklet",
            Self::WebAudio => "",
        }
    }

    /// The site folder `fixture.js` imports this host's package from.
    pub(crate) fn package(self) -> &'static str {
        match self {
            Self::AudioWorklet => "pkg-worklet",
            Self::WebAudio => "pkg",
        }
    }

    /// This host's cargo target folder under the step's output folder.
    pub(crate) fn build(self) -> &'static str {
        match self {
            Self::AudioWorklet => "worklet",
            Self::WebAudio => "webaudio",
        }
    }
}

/// The wasm-bindgen the acceptance.fixture-wasm-bindgen recipe stages, which
/// must be the version the fixture's Cargo.lock binds.
pub(crate) fn locked_wasm_bindgen(root: &Path, fixture: &str) -> PathBuf {
    let path = env::var_os(WASM_BINDGEN_PATH)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!(
                "{WASM_BINDGEN_PATH} is not set; the acceptance.fixture-wasm-bindgen recipe \
                 stages the locked wasm-bindgen it names"
            )
        });
    let expected = format!(
        "wasm-bindgen {}",
        locked_version(root, fixture, "wasm-bindgen")
    );
    let output = Command::new(&path)
        .arg("--version")
        .output()
        .unwrap_or_else(|error| panic!("running {} --version: {error}", path.display()));
    let reported = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && reported.trim_end() == expected,
        "{} reports {reported:?} ({}), but the fixture's Cargo.lock binds {expected}",
        path.display(),
        output.status
    );
    path
}

fn locked_version(root: &Path, fixture: &str, package: &str) -> String {
    let path = root.join(fixture).join("Cargo.lock");
    let lock = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
    let lock = toml::from_str::<toml::Value>(&lock)
        .unwrap_or_else(|error| panic!("parsing {}: {error}", path.display()));
    let versions: Vec<&str> = lock
        .get("package")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter(|entry| entry.get("name").and_then(toml::Value::as_str) == Some(package))
        .filter_map(|entry| entry.get("version").and_then(toml::Value::as_str))
        .collect();
    match versions.as_slice() {
        [version] => (*version).to_owned(),
        _ => panic!(
            "{} binds {package} at {versions:?}, not at one version",
            path.display()
        ),
    }
}

/// Builds `fixture` for `host` into `target_dir` and returns its `wasm`.
///
/// The worklet shares the wasm memory with the page, so its build rebuilds
/// std with atomics on the nightly the miri-toolchain pin names and adds the
/// target flags acacia-build gives an AudioWorklet build.
pub(crate) fn build(
    root: &Path,
    fixture: &str,
    target_dir: &Path,
    wasm: &str,
    host: Host,
) -> PathBuf {
    assert!(
        env::var_os("ACACIA_BENCH_RUN").is_none(),
        "browser fixture builds are forbidden during benchmark runs; run just bench build first"
    );
    let mut cargo = Command::new("cargo");
    cargo
        .current_dir(root)
        .env("RUSTUP_AUTO_INSTALL", "0")
        .args(["build", "--locked", "--manifest-path"])
        .arg(Path::new(fixture).join("Cargo.toml"))
        .args(["--target", "wasm32-unknown-unknown", "--target-dir"])
        .arg(target_dir);
    if host == Host::AudioWorklet {
        cargo
            .args(["--features", "worklet"])
            .env("RUSTUP_TOOLCHAIN", pin(root, "miri-toolchain"))
            .env("CARGO_UNSTABLE_BUILD_STD", "std,panic_abort")
            .env(
                "CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS",
                acacia_audio::WEB_WORKLET_RUSTFLAG,
            )
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS");
    }
    run(&mut cargo, &format!("building the {} fixture", host.name()));
    target_dir.join("wasm32-unknown-unknown/debug").join(wasm)
}

pub(crate) fn pin(root: &Path, key: &str) -> String {
    let path = root.join(".config/dev-tools.toml");
    let pins = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
    toml::from_str::<toml::Value>(&pins)
        .unwrap_or_else(|error| panic!("parsing {}: {error}", path.display()))
        .get(key)
        .and_then(toml::Value::as_str)
        .unwrap_or_else(|| panic!("{} has no {key} pin", path.display()))
        .to_owned()
}

pub(crate) fn run(command: &mut Command, what: &str) {
    let status = command
        .status()
        .unwrap_or_else(|error| panic!("starting {what}: {error}"));
    assert!(status.success(), "{what} failed with {status}");
}

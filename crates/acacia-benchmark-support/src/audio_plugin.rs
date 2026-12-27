use std::{path::PathBuf, process::Command};

/// The fixture processor and the plugin ABI crate it builds against, embedded
/// so the fixture compiles wherever the benchmark or test runs.
const FIXTURE_SOURCE: &str = include_str!("audio_plugin_fixture.rs");
const PLUGIN_API_SOURCE: &str = include_str!("../../acacia-audio-plugin-api/src/lib.rs");
const PLUGIN_API_BINDINGS: &str = include_str!("../../../bindings/output/ffi_acacia_audio_plugin_api.rs");

pub struct AudioPluginFixture {
    _directory: tempfile::TempDir,
    pub path: PathBuf,
    log: PathBuf,
}

fn rustc() -> Command {
    let mut command = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()));
    command.args(["--edition=2024", "-C", "panic=abort", "-D", "warnings"]);
    command
}

fn run_rustc(command: &mut Command) {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

impl AudioPluginFixture {
    pub fn new(mode: u32) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let api_dir = directory.path().join("crates/acacia-audio-plugin-api/src");
        let bindings_dir = directory.path().join("bindings/output");
        std::fs::create_dir_all(&api_dir).unwrap();
        std::fs::create_dir_all(&bindings_dir).unwrap();
        let api_source = api_dir.join("lib.rs");
        std::fs::write(&api_source, PLUGIN_API_SOURCE).unwrap();
        std::fs::write(bindings_dir.join("ffi_acacia_audio_plugin_api.rs"), PLUGIN_API_BINDINGS).unwrap();
        let api_rlib = directory.path().join("libacacia_audio_plugin_api.rlib");
        run_rustc(
            rustc()
                .args(["--crate-type=rlib", "--crate-name=acacia_audio_plugin_api"])
                .arg(&api_source)
                .arg("-o")
                .arg(&api_rlib),
        );

        let fixture_source = directory.path().join("audio_plugin_fixture.rs");
        std::fs::write(&fixture_source, FIXTURE_SOURCE).unwrap();
        let extension = if cfg!(target_os = "macos") { "dylib" } else { "so" };
        let path = directory.path().join(format!("processor.{extension}"));
        let log = directory.path().join("unloaded.txt");
        let dependency = directory.path().join(format!("libfixture_dependency.{extension}"));

        if mode == 6 {
            let source = directory.path().join("dependency.rs");
            std::fs::write(
                &source,
                "#[unsafe(no_mangle)]\npub extern \"C\" fn fixture_dependency() -> i32 { 2 }\n",
            )
            .unwrap();
            let mut provider = rustc();
            provider.args(["--crate-type=cdylib", "--crate-name=fixture_dependency"]);
            if cfg!(target_os = "macos") {
                provider
                    .args(["-C", "link-arg=-install_name", "-C"])
                    .arg(format!("link-arg={}", dependency.display()));
            } else {
                provider.args(["-C", "link-arg=-Wl,-soname,libfixture_dependency.so"]);
            }
            run_rustc(provider.arg(&source).arg("-o").arg(&dependency));
        }

        let mut command = rustc();
        command
            .args([
                "--crate-type=cdylib",
                "--crate-name=audio_plugin_fixture",
                "--check-cfg",
                r#"cfg(mode,values("0","1","2","3","4","5","6"))"#,
            ])
            .arg("--cfg")
            .arg(format!("mode=\"{mode}\""))
            .arg("--extern")
            .arg(format!("acacia_audio_plugin_api={}", api_rlib.display()))
            .env("ACACIA_AUDIO_PLUGIN_PROBE_FILE", log.to_str().unwrap())
            .arg(&fixture_source)
            .arg("-o")
            .arg(&path);
        if mode == 6 {
            command
                .arg("-L")
                .arg(format!("native={}", directory.path().display()))
                .args(["-l", "dylib=fixture_dependency"]);
        }
        run_rustc(&mut command);

        if mode == 6 {
            std::fs::remove_file(dependency).unwrap();
        }
        Self {
            _directory: directory,
            path,
            log,
        }
    }

    pub fn counts(&self) -> Vec<[u32; 4]> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(|line| {
                line.split_whitespace()
                    .map(|value| value.parse().unwrap())
                    .collect::<Vec<_>>()
                    .try_into()
                    .unwrap()
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "tests/audio_plugin.rs"]
mod tests;

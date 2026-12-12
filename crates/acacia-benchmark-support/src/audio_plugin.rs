use std::{path::PathBuf, process::Command};

pub struct AudioPluginFixture {
    _directory: tempfile::TempDir,
    pub path: PathBuf,
    log: PathBuf,
}

fn compiler() -> Command {
    let mut command = Command::new(std::env::var_os("CC").unwrap_or_else(|| "cc".into()));
    command.arg(if cfg!(target_os = "macos") {
        "-dynamiclib"
    } else {
        "-shared"
    });
    command.args(["-std=c11", "-fPIC", "-Wall", "-Wextra", "-Werror"]);
    command
}

impl AudioPluginFixture {
    pub fn new(mode: u32) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let path = directory.path().join(if cfg!(target_os = "macos") {
            "processor.dylib"
        } else {
            "processor.so"
        });
        let log = directory.path().join("unloaded.txt");
        let dependency = directory.path().join(if cfg!(target_os = "macos") {
            "fixture_dependency.dylib"
        } else {
            "fixture_dependency.so"
        });
        let mut command = compiler();
        if mode == 6 {
            let source = directory.path().join("dependency.c");
            std::fs::write(&source, "int fixture_dependency(void) { return 2; }\n").unwrap();
            let mut provider = compiler();
            if cfg!(target_os = "macos") {
                provider.arg("-install_name").arg(&dependency);
            }
            let output = provider.arg(source).arg("-o").arg(&dependency).output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        }
        command
            .arg(format!("-DMODE={mode}"))
            .arg(format!(
                "-DAUDIO_PROCESSOR_ABI_VERSION={}",
                acacia_audio_plugin_api::AUDIO_PROCESSOR_ABI_VERSION
            ))
            .arg(format!("-DPROBE_FILE={:?}", log.to_str().unwrap()))
            .arg("-I")
            .arg(root.join("../../bindings/output"))
            .arg(root.join("src/audio_plugin_fixture.c"))
            .arg("-o")
            .arg(&path);
        if mode == 6 {
            command.arg(&dependency);
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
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

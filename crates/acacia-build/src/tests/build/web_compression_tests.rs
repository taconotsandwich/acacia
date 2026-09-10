struct WebCompressionProject {
    dir: tempfile::TempDir,
    cli: PathBuf,
    compiler_log: PathBuf,
}

impl WebCompressionProject {
    fn new() -> Self {
        use std::os::unix::fs::PermissionsExt;

        let cli = std::env::var_os("ACACIA_TEST_CLI")
            .map(PathBuf::from)
            .expect("ACACIA_TEST_CLI must name the current acacia CLI binary");
        let compiler = std::env::var_os("ACACIA_TEST_WASM_CC")
            .expect("ACACIA_TEST_WASM_CC must name a WebAssembly-capable C compiler");
        let archiver = std::env::var_os("ACACIA_TEST_WASM_AR")
            .expect("ACACIA_TEST_WASM_AR must name its WebAssembly archiver");
        let dir = tempfile::tempdir().unwrap();
        let compiler_log = dir.path().join("compiler.log");
        let wrapper = dir.path().join("C compiler");
        std::fs::write(
            &wrapper,
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$ACACIA_TEST_COMPILER_LOG\"\nexec \"$ACACIA_TEST_WASM_CC\" \"$@\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::create_dir(dir.path().join(".cargo")).unwrap();
        let env = std::collections::BTreeMap::from([
            ("CC_wasm32_unknown_unknown", wrapper.to_str().unwrap()),
            ("AR_wasm32_unknown_unknown", archiver.to_str().unwrap()),
            ("CFLAGS_wasm32_unknown_unknown", "-DACACIA_COMPILER_SETTING=1"),
            ("ACACIA_TEST_WASM_CC", compiler.to_str().unwrap()),
            ("ACACIA_TEST_COMPILER_LOG", compiler_log.to_str().unwrap()),
        ]);
        let config = std::collections::BTreeMap::from([("env", env)]);
        std::fs::write(
            dir.path().join(".cargo/config.toml"),
            toml::to_string(&config).unwrap(),
        )
        .unwrap();
        std::fs::create_dir(dir.path().join("assets")).unwrap();
        for name in ["first.png", "second.png"] {
            std::fs::write(
                dir.path().join("assets").join(name),
                include_bytes!("fixtures/compression.png"),
            )
            .unwrap();
        }
        Self { dir, cli, compiler_log }
    }

    fn build(&self, compression: &str, groups: &str) -> BinaryCatalog {
        std::fs::write(
            self.dir.path().join("acacia.toml"),
            format!(
                r#"
[project]
name = "web-compression"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-platform-web", "acacia-window", "acacia-audio"]
[build.release]
pack_compression = "{compression}"
{groups}
"#
            ),
        )
        .unwrap();
        let log_path = self.dir.path().join("build.log");
        let output = std::fs::File::create(&log_path).unwrap();
        let status = std::process::Command::new(&self.cli)
            .args(["build", "--project"])
            .arg(self.dir.path())
            .args(["--profile", "release", "--target", "web"])
            .current_dir(self.dir.path())
            .env_remove("CC_wasm32-unknown-unknown")
            .env_remove("CC_wasm32_unknown_unknown")
            .env_remove("AR_wasm32-unknown-unknown")
            .env_remove("AR_wasm32_unknown_unknown")
            .env_remove("CFLAGS_wasm32_unknown_unknown")
            .env_remove("ACACIA_TEST_COMPILER_LOG")
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .status()
            .unwrap();
        assert!(
            status.success(),
            "Web Release failed: {}",
            std::fs::read_to_string(log_path).unwrap()
        );
        let build = self.dir.path().join("build/web/release");
        assert!(build.join("bundle/index.html").is_file());
        assert!(build.join("bundle/_headers").is_file());
        BinaryCatalog::from_bytes(&std::fs::read(build.join("data/catalog.bin")).unwrap()).unwrap()
    }
}

#[test]
#[ignore = "builds a Web AudioWorklet Release; requires ACACIA_TEST_CLI, ACACIA_TEST_WASM_CC, and ACACIA_TEST_WASM_AR"]
fn web_release_uses_configured_c_tools_and_shared_memory_flags() {
    let project = WebCompressionProject::new();
    let catalog = project.build("zstd", "");
    assert_eq!(catalog.all_entries().len(), 2);
    for entry in catalog.all_entries() {
        assert_eq!(
            catalog.group_descriptor(entry.content_group).unwrap().compression,
            Compression::Zstd,
        );
    }
    let invocations = std::fs::read_to_string(&project.compiler_log).unwrap();
    let compile = invocations.lines()
        .find(|line| line.contains("zstd/lib/") && line.contains(" -c "))
        .expect("Zstd C sources must compile through the configured wrapper");
    for flag in ["--target=wasm32-unknown-unknown", "-DACACIA_COMPILER_SETTING=1", "-matomics", "-mbulk-memory"] {
        assert!(compile.contains(flag), "missing {flag}: {compile}");
    }
}

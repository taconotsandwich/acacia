use super::{browser, fs, json, output, run, staging, Command, Duration, Path, ProcessGuard};
use serde_json::Value;
use std::{ffi::OsString, net::TcpListener, path::PathBuf, time::Instant};

pub(super) struct Gameplay {
    bundle: PathBuf,
    init: PathBuf,
    sockets: PathBuf,
    port: u16,
    _server: ProcessGuard,
    browser_version: String,
    wasm: Vec<String>,
}

impl Gameplay {
    pub(super) fn prepare(workspace: &Path, logs: &Path) -> Self {
        let browser_version = browser::version();
        let project = workspace.join("target/acacia-dev/server-images/projects/browser");
        staging::stage_browser(workspace, &project);
        // build-image built the CLI and its sibling import worker into this target.
        let target = std::env::var_os("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| workspace.join("target"));
        let cli = workspace.join(target).join("debug/acacia");
        run(
            workspace,
            logs,
            "browser-build",
            cli.to_str().unwrap(),
            &[
                "build".into(),
                "--project".into(),
                project.clone().into_os_string(),
                "--target".into(),
                "web".into(),
                "--profile".into(),
                "dev".into(),
            ],
            &[],
            Some(Duration::from_secs(3600)),
        );
        let bundle = project.join("builds/web/dev/bundle");
        assert!(
            bundle.join("index.html").is_file(),
            "compiled browser bundle"
        );
        let mut wasm = Vec::new();
        collect_wasm(workspace, &bundle, &mut wasm);
        assert!(
            wasm.len() >= 2,
            "browser must contain engine and .NET WebAssembly"
        );
        let git_dir = output(
            workspace,
            "git",
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        );
        // Unix-domain socket paths are short even when the worktree path is long.
        let sockets = Path::new(&git_dir)
            .parent()
            .unwrap()
            .join("target/ab")
            .join(std::process::id().to_string());
        let init = logs.join("browser-init.js");
        fs::write(&init, browser::INIT).unwrap();
        let port = TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let arguments = vec![
            "serve-web".into(),
            bundle.clone().into_os_string(),
            "--port".into(),
            port.to_string().into(),
        ];
        let server = ProcessGuard::spawn_with_args(
            Path::new(env!("CARGO_BIN_EXE_acacia-dev")),
            &arguments,
            workspace,
            logs,
            "browser-http",
            &[],
        );
        wait_status(
            workspace,
            &format!("http://127.0.0.1:{port}/"),
            "200",
            Duration::from_secs(15),
        );
        Self {
            bundle,
            init,
            sockets,
            port,
            _server: server,
            browser_version,
            wasm,
        }
    }

    pub(super) fn verify(
        &self,
        workspace: &Path,
        logs: &Path,
        engine: &str,
        variant: &str,
        image: &str,
    ) -> Value {
        let logs = logs.join(format!("{variant}-gameplay"));
        fs::create_dir_all(&logs).unwrap();
        let server = Container::new(
            engine,
            format!("acacia-gameplay-{}-{variant}", std::process::id()),
            &logs,
        );
        let origin = format!("http://127.0.0.1:{}", self.port);
        output(
            workspace,
            engine,
            &[
                "run",
                "-d",
                "--name",
                &server.name,
                "--platform",
                "linux/amd64",
                "--env",
                "ACACIA_CONFORMANCE_ROLE=server",
                "--env",
                "ACACIA_CONFORMANCE_TRANSPORT=dual",
                "--env",
                "ACACIA_CONFORMANCE_INSTANCE_TOKEN=browser-gameplay",
                "--env",
                "ACACIA_CONFORMANCE_GAME_HOST=0.0.0.0",
                "--env",
                "ACACIA_CONFORMANCE_HTTP_HOST=0.0.0.0",
                "--env",
                "ACACIA_CONFORMANCE_NETWORK_PORT=7777",
                "--env",
                "ACACIA_CONFORMANCE_HTTP_PORT=8080",
                "--env",
                &format!("ACACIA_CONFORMANCE_BROWSER_ORIGINS={origin}"),
                "--publish",
                "127.0.0.1::7777/udp",
                "--publish",
                "127.0.0.1::7777/tcp",
                "--publish",
                "127.0.0.1::8080/tcp",
                image,
            ],
        );
        let http = server.binding(workspace, "8080/tcp");
        let socket = server.binding(workspace, "7777/tcp");
        let endpoint = format!("http://{http}");
        wait_status(
            workspace,
            &format!("{endpoint}/health/live"),
            "200",
            Duration::from_secs(60),
        );
        assert_eq!(
            http_status(workspace, "GET", &format!("{endpoint}/health/ready")),
            "503"
        );
        assert_eq!(
            http_status(workspace, "POST", &format!("{endpoint}/control/ready")),
            "202"
        );
        wait_status(
            workspace,
            &format!("{endpoint}/health/ready"),
            "200",
            Duration::from_secs(30),
        );

        let url = format!("{origin}/?ticket={endpoint}/ticket&socket=wss://{socket}/acacia");
        let mut observer = browser::Browser::open(
            &logs,
            &self.sockets,
            "observer",
            &format!("{url}&observer=true"),
            &self.init,
        );
        let mut primary = browser::Browser::open(
            &logs,
            &self.sockets,
            "primary",
            &format!("{url}&observer=false"),
            &self.init,
        );
        let quic = Container::new(engine, format!("{}-quic", server.name), &logs);
        let role = if variant == "rust" {
            "runtime-native-client"
        } else {
            "runtime-client"
        };
        let arguments: Vec<OsString> = [
            "run",
            "--rm",
            "--name",
            &quic.name,
            "--network",
            &format!("container:{}", server.name),
            "--env",
            &format!("ACACIA_CONFORMANCE_ROLE={role}"),
            "--env",
            "ACACIA_CONFORMANCE_TRANSPORT=quic",
            "--env",
            "ACACIA_CONFORMANCE_NETWORK_PORT=7777",
            "--env",
            "ACACIA_CONFORMANCE_HTTP_BASE=http://127.0.0.1:8080",
            "--env",
            "ACACIA_CONFORMANCE_CLIENT_NONCE=18446744073709551610",
            "--env",
            "ACACIA_CONFORMANCE_CLIENT_HOLD_MS=60000",
            image,
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        let mut client = ProcessGuard::spawn_with_args(
            Path::new(engine),
            &arguments,
            workspace,
            &logs,
            "quic-client",
            &[],
        );
        let primary_result = primary.finish(false);
        let observer_result = observer.finish(true);
        assert!(
            client
                .wait_timeout(Duration::from_secs(85))
                .is_some_and(|status| status.success()),
            "concurrent QUIC client failed\n{}",
            client.logs()
        );
        assert!(
            client
                .logs()
                .contains("ACACIA_BACKEND_CONFORMANCE_RUNTIME_CLIENT {\"Succeeded\":true,"),
            "concurrent QUIC client did not authenticate\n{}",
            client.logs()
        );
        drop(primary);
        drop(observer);
        output(
            workspace,
            engine,
            &["kill", "--signal", "TERM", &server.name],
        );
        let mut stopped = ProcessGuard::spawn_with_args(
            Path::new(engine),
            &["wait".into(), server.name.clone().into()],
            workspace,
            &logs,
            "server-stop",
            &[],
        );
        assert!(
            stopped
                .wait_timeout(Duration::from_secs(35))
                .is_some_and(|status| status.success()),
            "server did not stop after SIGTERM\n{}",
            stopped.logs()
        );
        assert_eq!(
            fs::read_to_string(&stopped.stdout_path).unwrap().trim(),
            "0",
            "clean server shutdown"
        );
        json!({
            "image_id": image, "variant": variant, "passed": true, "bundle": self.bundle,
            "browser": self.browser_version, "wasm_sha256": self.wasm,
            "primary": primary_result, "observer": observer_result, "concurrent_quic": true,
            "sigterm_exit": 0,
        })
    }
}

impl Drop for Gameplay {
    fn drop(&mut self) {
        if self.sockets.exists() {
            let _ = fs::remove_dir_all(&self.sockets);
        }
    }
}

fn collect_wasm(workspace: &Path, directory: &Path, hashes: &mut Vec<String>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_wasm(workspace, &path, hashes);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "wasm")
        {
            let bytes = fs::read(&path).unwrap();
            assert!(
                bytes.starts_with(b"\0asm"),
                "valid WebAssembly: {}",
                path.display()
            );
            hashes.push(output(
                workspace,
                "sha256sum",
                &["--", path.to_str().unwrap()],
            ));
        }
    }
    hashes.sort();
}

fn http_status(workspace: &Path, method: &str, url: &str) -> String {
    let result = Command::new("curl")
        .current_dir(workspace)
        .args([
            "--silent",
            "--max-time",
            "2",
            "--request",
            method,
            "--output",
            "/dev/null",
            "--write-out",
            "%{http_code}",
            url,
        ])
        .output()
        .unwrap();
    String::from_utf8_lossy(&result.stdout).trim().to_owned()
}

fn wait_status(workspace: &Path, url: &str, expected: &str, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        if http_status(workspace, "GET", url) == expected {
            return;
        }
        assert!(Instant::now() < deadline, "{url} did not return {expected}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

struct Container<'a> {
    engine: &'a str,
    name: String,
    logs: PathBuf,
}

impl<'a> Container<'a> {
    fn new(engine: &'a str, name: String, logs: &Path) -> Self {
        Self {
            engine,
            name,
            logs: logs.to_owned(),
        }
    }

    fn binding(&self, workspace: &Path, port: &str) -> String {
        let binding = output(workspace, self.engine, &["port", &self.name, port]);
        let port = binding
            .strip_prefix("127.0.0.1:")
            .expect("one loopback container port");
        port.parse::<u16>().expect("published container port");
        binding
    }
}

impl Drop for Container<'_> {
    fn drop(&mut self) {
        if let Ok(logs) = Command::new(self.engine)
            .args(["logs", &self.name])
            .output()
        {
            let _ = fs::write(
                self.logs.join(format!("{}.stdout.log", self.name)),
                &logs.stdout,
            );
            let _ = fs::write(
                self.logs.join(format!("{}.stderr.log", self.name)),
                &logs.stderr,
            );
        }
        let _ = Command::new(self.engine)
            .args(["rm", "-f", &self.name])
            .output();
    }
}

use super::{fs, process::ProcessGuard, Command, Duration, Path};
use serde_json::{json, Value};
use std::{ffi::OsString, path::PathBuf};

pub(super) struct Browser {
    executable: PathBuf,
    session: String,
    directory: PathBuf,
    environment: Vec<(&'static str, String)>,
    arguments: Vec<OsString>,
    sequence: usize,
}

impl Browser {
    pub(super) fn open(logs: &Path, sockets: &Path, name: &str, url: &str, init: &Path) -> Self {
        let directory = logs.join(name);
        fs::create_dir_all(&directory).unwrap();
        fs::create_dir_all(sockets).unwrap();
        let executable = std::env::var_os("ACACIA_AGENT_BROWSER")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("agent-browser"));
        let session = format!("acacia-gameplay-{}-{name}", std::process::id());
        let arguments = vec![
            "--session".into(),
            session.clone().into(),
            "--profile".into(),
            directory.join("profile").into_os_string(),
            "--init-script".into(),
            init.as_os_str().to_owned(),
            // Headless Chromium exposes navigator.gpu but no adapter unless
            // WebGPU is forced on, which falls back to SwiftShader.
            "--args".into(),
            "--enable-unsafe-webgpu".into(),
            "--ignore-https-errors".into(),
            "--json".into(),
        ];
        let environment = vec![
            (
                "AGENT_BROWSER_SOCKET_DIR",
                sockets.to_string_lossy().into_owned(),
            ),
            (
                "XDG_DATA_HOME",
                logs.join("browser-data").to_string_lossy().into_owned(),
            ),
            ("AGENT_BROWSER_DEFAULT_TIMEOUT", "110000".into()),
        ];
        let mut browser = Self {
            executable,
            session,
            directory,
            environment,
            arguments,
            sequence: 0,
        };
        browser.command(&["open", url], Duration::from_secs(120));
        browser
    }

    fn command(&mut self, arguments: &[&str], timeout: Duration) -> Value {
        let mut all = self.arguments.clone();
        all.extend(arguments.iter().map(OsString::from));
        self.sequence += 1;
        let name = format!("{:02}-{}", self.sequence, arguments[0]);
        let mut process = ProcessGuard::spawn_with_args(
            &self.executable,
            &all,
            &self.directory,
            &self.directory,
            &name,
            &self.environment,
        );
        let status = process.wait_timeout(timeout);
        assert!(
            status.is_some_and(|status| status.success()),
            "browser {} failed: {status:?}\n{}",
            self.session,
            process.logs()
        );
        let result: Value = serde_json::from_slice(&fs::read(&process.stdout_path).unwrap())
            .unwrap_or_else(|error| panic!("browser JSON: {error}\n{}", process.logs()));
        if let Some(commands) = result.as_array() {
            for command in commands {
                assert_eq!(
                    command["success"], true,
                    "browser {}: {command}",
                    self.session
                );
            }
            return Value::Array(
                commands
                    .iter()
                    .map(|command| command["result"].clone())
                    .collect(),
            );
        }
        assert_eq!(
            result["success"], true,
            "browser {}: {result}",
            self.session
        );
        result["data"].clone()
    }

    pub(super) fn finish(&mut self, observer: bool) -> Value {
        let screenshot = serde_json::to_string(&self.directory.join("completed.png")).unwrap();
        let evidence = self.command(
            &[
                "batch", "--bail",
                "wait --fn 'globalThis.acaciaGameplayResult !== undefined' --timeout 100000",
                "eval 'JSON.stringify({result:globalThis.acaciaGameplayResult,errors:globalThis.acaciaGameplayErrors,secure:globalThis.isSecureContext,webgpu:!!navigator.gpu,userAgent:navigator.userAgent})'",
                &format!("screenshot {screenshot}"),
            ],
            Duration::from_secs(145),
        );
        let evidence: Value =
            serde_json::from_str(evidence[1]["result"].as_str().expect("browser evidence"))
                .unwrap();
        assert_eq!(evidence["errors"], json!([]), "{evidence}");
        assert_eq!(evidence["secure"], true, "{evidence}");
        assert_eq!(evidence["webgpu"], true, "{evidence}");
        assert_eq!(evidence["result"]["Succeeded"], true, "{evidence}");
        assert_eq!(evidence["result"]["Observer"], observer, "{evidence}");
        json!({"session": self.session, "evidence": evidence, "logs": self.directory})
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let mut arguments = self.arguments.clone();
            arguments.extend([
                OsString::from("batch"),
                OsString::from("console"),
                OsString::from("errors"),
                OsString::from(format!(
                    "screenshot {}",
                    self.directory.join("failed.png").display()
                )),
            ]);
            let mut diagnostics = ProcessGuard::spawn_with_args(
                &self.executable,
                &arguments,
                &self.directory,
                &self.directory,
                "diagnostics",
                &self.environment,
            );
            let _ = diagnostics.wait_timeout(Duration::from_secs(20));
            eprintln!("browser failure evidence: {}", diagnostics.logs());
        }
        let mut arguments = self.arguments.clone();
        arguments.push("close".into());
        let mut process = ProcessGuard::spawn_with_args(
            &self.executable,
            &arguments,
            &self.directory,
            &self.directory,
            "close",
            &self.environment,
        );
        if !process
            .wait_timeout(Duration::from_secs(20))
            .is_some_and(|status| status.success())
        {
            eprintln!(
                "failed to close browser {}: {}",
                self.session,
                process.logs()
            );
            return;
        }
        // These profiles are created only for this fixture's named sessions.
        if let Err(error) = fs::remove_dir_all(self.directory.join("profile")) {
            eprintln!("remove test browser profile: {error}");
        }
    }
}

pub(super) fn version() -> String {
    let executable =
        std::env::var_os("ACACIA_AGENT_BROWSER").unwrap_or_else(|| "agent-browser".into());
    let result = Command::new(executable)
        .arg("--version")
        .output()
        .expect("agent-browser is required; set ACACIA_AGENT_BROWSER to its executable");
    assert!(result.status.success(), "agent-browser version failed");
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}

pub(super) const INIT: &str = r#"
globalThis.acaciaConformanceOptions = () => {
    const query = new URL(globalThis.location.href).searchParams;
    return JSON.stringify({
        TicketUrl: query.get("ticket"),
        SocketUrl: query.get("socket"),
        Observer: query.get("observer") === "true"
    });
};
globalThis.acaciaGameplayErrors = [];
globalThis.addEventListener("error", event => {
    globalThis.acaciaGameplayErrors.push(String(event.message));
});
globalThis.addEventListener("unhandledrejection", event => {
    globalThis.acaciaGameplayErrors.push(String(event.reason));
});
for (const method of ["log", "info", "warn", "error"]) {
    const original = console[method].bind(console);
    console[method] = (...values) => {
        original(...values);
        if (method === "error") globalThis.acaciaGameplayErrors.push(values.map(String).join(" "));
        for (const value of values) {
            if (typeof value !== "string") continue;
            const marker = "ACACIA_GAMEPLAY_CLIENT ";
            const index = value.indexOf(marker);
            if (index >= 0) globalThis.acaciaGameplayResult = JSON.parse(value.slice(index + marker.length));
        }
    };
}
"#;

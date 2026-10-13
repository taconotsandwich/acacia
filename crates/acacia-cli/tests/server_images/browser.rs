use super::{fs, Duration, Path};
use acacia_browser_test_support::{chrome_for_testing, Browser as Chrome, Launch};
use serde_json::{json, Value};
use std::path::PathBuf;

pub(super) struct Browser {
    browser: Chrome,
    session: String,
    directory: PathBuf,
}

impl Browser {
    pub(super) fn open(logs: &Path, name: &str, url: &str) -> Self {
        let directory = logs.join(name);
        fs::create_dir_all(&directory).unwrap();
        let chrome = chrome_for_testing().expect("pinned Chrome for Testing");
        let mut browser = Chrome::launch(
            &chrome,
            Launch {
                args: &["--enable-unsafe-webgpu"],
                init_script: Some(INIT),
                ignore_certificate_errors: true,
                evidence: Some(&directory),
            },
        );
        browser.navigate(url);
        Self {
            browser,
            session: format!("acacia-gameplay-{}-{name}", std::process::id()),
            directory,
        }
    }

    pub(super) fn finish(&mut self, observer: bool) -> Value {
        self.browser.wait_for(
            "globalThis.acaciaGameplayResult !== undefined",
            Duration::from_secs(100),
        );
        let evidence = self.browser.evaluate(
            "({result:globalThis.acaciaGameplayResult,errors:globalThis.acaciaGameplayErrors,secure:globalThis.isSecureContext,webgpu:!!navigator.gpu,userAgent:navigator.userAgent})",
        );
        self.browser
            .screenshot(&self.directory.join("completed.png"));
        fs::write(
            self.directory.join("evidence.json"),
            serde_json::to_vec_pretty(&evidence).unwrap(),
        )
        .unwrap();
        assert_eq!(evidence["errors"], json!([]), "{evidence}");
        assert_eq!(
            self.browser.errors(),
            Vec::<String>::new(),
            "browser exceptions"
        );
        assert_eq!(evidence["secure"], true, "{evidence}");
        assert_eq!(evidence["webgpu"], true, "{evidence}");
        assert_eq!(evidence["result"]["Succeeded"], true, "{evidence}");
        assert_eq!(evidence["result"]["Observer"], observer, "{evidence}");
        json!({"session": self.session, "evidence": evidence, "logs": self.directory})
    }
}

pub(super) fn version() -> String {
    chrome_for_testing().expect("pinned Chrome for Testing");
    acacia_browser_test_support::version().to_owned()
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

//! Every step whose tests drive the pinned Chrome for Testing takes the
//! `chrome-for-testing` probe, so a host without that browser reports the step
//! unavailable instead of failing it after its build.

use super::*;

/// The test modules that launch the pinned browser, as the filters steps name
/// them by.
const BROWSER_TEST_MODULES: &[&str] = &[
    "audio_web_output::",
    "audio_web_input::",
    "managed_web_project::",
    "server_images::server_images",
    "web_export::",
];

fn drives_the_browser(step: &CatalogStep, module: &str) -> bool {
    step.command_words().iter().any(|word| word.starts_with(module))
}

/// The browser steps without the probe, and the modules no step runs.
fn unprobed(steps: &[CatalogStep]) -> Vec<String> {
    let mut findings = Vec::new();
    for module in BROWSER_TEST_MODULES {
        let browser_steps = steps
            .iter()
            .filter(|step| drives_the_browser(step, module))
            .collect::<Vec<_>>();
        if browser_steps.is_empty() {
            findings.push(format!("no step runs {module}"));
        }
        findings.extend(
            browser_steps
                .into_iter()
                .filter(|step| !step.needs_probe("chrome-for-testing"))
                .map(|step| step.id.clone()),
        );
    }
    findings
}

#[test]
fn every_browser_step_probes_chrome_for_testing() {
    let findings = unprobed(&live_catalog_steps());
    assert!(
        findings.is_empty(),
        "browser steps missing `probe=chrome-for-testing`:\n{}",
        findings.join("\n")
    );
}

#[test]
fn a_browser_step_without_the_probe_is_named() {
    let mut audio = catalog_step(
        "web.audio-output-state",
        Some("libtest"),
        &["cargo", "test", "audio_web_output::"],
    );
    audio.probes = vec!["chrome-for-testing".to_owned()];
    let mut input = catalog_step(
        "web.audio-input-state",
        Some("libtest"),
        &["cargo", "test", "audio_web_input::"],
    );
    input.probes = vec!["chrome-for-testing".to_owned()];
    let mut managed = catalog_step(
        "web.project-tests-managed",
        Some("libtest"),
        &["cargo", "test", "managed_web_project::managed_cases"],
    );
    managed.probes = vec!["gpu-adapter-any".to_owned()];
    let mut server = catalog_step(
        "net.server-images",
        Some("libtest"),
        &["cargo", "test", "server_images::server_images"],
    );
    server.probes = vec!["oci-engine".to_owned(), "chrome-for-testing".to_owned()];
    let mut web_export = catalog_step("web.cli-export", Some("libtest"), &["cargo", "test", "web_export::"]);
    web_export.probes = vec!["chrome-for-testing".to_owned(), "gpu-adapter-any".to_owned()];
    let plain = catalog_step("fast.rustfmt", None, &["cargo", "fmt", "--check"]);

    assert_eq!(
        unprobed(&[
            audio.clone(),
            input.clone(),
            managed,
            server.clone(),
            web_export.clone(),
            plain.clone()
        ]),
        ["web.project-tests-managed"]
    );
    assert_eq!(
        unprobed(&[audio, input, server, web_export, plain]),
        ["no step runs managed_web_project::"]
    );
}

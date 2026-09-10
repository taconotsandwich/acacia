use std::path::Path;

use crate::platform::TargetPlatform;

pub(super) fn is_library(target: TargetPlatform) -> bool {
    matches!(
        target,
        TargetPlatform::Android
            | TargetPlatform::Ios
            | TargetPlatform::IosSimulator
            | TargetPlatform::Web
    )
}

pub(super) fn source_name(target: TargetPlatform) -> &'static str {
    if is_library(target) {
        "lib.rs"
    } else {
        "main.rs"
    }
}

pub(super) fn cargo_target(target: TargetPlatform) -> &'static str {
    match target {
        TargetPlatform::Android | TargetPlatform::Web => "[lib]\nname = \"acacia_runtime\"\npath = \"src/lib.rs\"\ncrate-type = [\"cdylib\"]\n",
        TargetPlatform::Ios | TargetPlatform::IosSimulator => "[lib]\nname = \"acacia_runtime\"\npath = \"src/lib.rs\"\ncrate-type = [\"staticlib\"]\n",
        _ => "[[bin]]\nname = \"acacia-runtime\"\npath = \"src/main.rs\"\n",
    }
}

pub(super) fn dependencies(runtime: &Path, target: TargetPlatform, tests: bool) -> String {
    if target == TargetPlatform::Android && tests {
        let path = runtime
            .parent()
            .expect("runtime lives in crates")
            .join("acacia-winit");
        format!(
            "acacia-winit = {{ path = \"{}\", default-features = false }}\n",
            super::toml_escape(&path.display().to_string())
        )
    } else {
        String::new()
    }
}

pub(super) fn test_main(target: TargetPlatform) -> &'static str {
    match target {
        TargetPlatform::Android => ANDROID_TEST_ENTRY,
        TargetPlatform::Ios | TargetPlatform::IosSimulator => IOS_TEST_ENTRY,
        TargetPlatform::Web => {
            "pub use acacia_runtime::*;\npub use acacia_test_host::web::WebTestWorker;\n"
        }
        _ => DESKTOP_TEST_ENTRY,
    }
}

const DESKTOP_TEST_ENTRY: &str = r#"extern crate acacia_test;
fn main() {
    if let Err(error) = acacia_test_host::run_packaged_player() {
        eprintln!("acacia Player test host failed: {error}");
        std::process::exit(1);
    }
}
"#;

const ANDROID_TEST_ENTRY: &str = r#"extern crate acacia_test;
#[no_mangle]
fn android_main(android_app: acacia_winit::AndroidApp) {
    acacia_runtime::init_logging();
    acacia_runtime::android::prepare_assets(&android_app);
    let worker = std::thread::spawn(|| acacia_test_host::run_packaged_player_tcp(40123));
    while !worker.is_finished() {
        android_app.poll_events(Some(std::time::Duration::from_millis(10)), |_| {});
    }
    match worker.join() {
        Ok(Ok(())) => {}
        Ok(Err(error)) => eprintln!("acacia Player test host failed: {error}"),
        Err(_) => eprintln!("acacia Player test host panicked"),
    }
}
"#;

const IOS_TEST_ENTRY: &str = r#"extern crate acacia_test;
#[no_mangle]
pub extern "C" fn acacia_runtime_run_native() -> i32 {
    let result = std::panic::catch_unwind(|| {
        acacia_runtime::init_logging();
        let port = match std::env::var("ACACIA_TEST_PORT") {
            Ok(value) => value.parse::<u16>().map_err(|error| format!("invalid ACACIA_TEST_PORT: {error}"))?,
            Err(std::env::VarError::NotPresent) => 40123,
            Err(error) => return Err(error.to_string()),
        };
        acacia_test_host::run_packaged_player_tcp(port)
    });
    match result {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => { eprintln!("acacia Player test host failed: {error}"); -1 }
        Err(_) => { eprintln!("acacia Player test host panicked"); -1 }
    }
}
"#;

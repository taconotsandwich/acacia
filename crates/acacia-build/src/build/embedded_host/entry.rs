use crate::platform::TargetPlatform;

pub(super) fn is_library(target: TargetPlatform) -> bool {
    matches!(
        target,
        TargetPlatform::Android | TargetPlatform::Ios | TargetPlatform::IosSimulator | TargetPlatform::Web
    )
}

pub(super) fn source_name(target: TargetPlatform) -> &'static str {
    if is_library(target) { "lib.rs" } else { "main.rs" }
}

pub(super) fn cargo_target(target: TargetPlatform) -> &'static str {
    match target {
        TargetPlatform::Android | TargetPlatform::Web => {
            "[lib]\nname = \"acacia_runtime\"\npath = \"src/lib.rs\"\ncrate-type = [\"cdylib\"]\n"
        }
        TargetPlatform::Ios | TargetPlatform::IosSimulator => {
            "[lib]\nname = \"acacia_runtime\"\npath = \"src/lib.rs\"\ncrate-type = [\"staticlib\"]\n"
        }
        _ => "[[bin]]\nname = \"acacia-runtime\"\npath = \"src/main.rs\"\n",
    }
}

pub(super) const LIBRARY_ENTRY: &str =
    "#[used]\nstatic RETAIN_RUNTIME_EXPORTS: fn() = acacia_runtime::retain_cdylib_exports;\n";

pub(super) fn test_main(target: TargetPlatform, allocator_omitted_reason: Option<&str>) -> String {
    let allocator = if allocator_omitted_reason.is_none() {
        "#[global_allocator]\n\
         static TEST_ALLOCATOR: acacia_test::engine::ProcessCountingAllocator = \
         acacia_test::engine::ProcessCountingAllocator;\n"
    } else {
        ""
    };
    let record_reason = match allocator_omitted_reason {
        Some(reason) => {
            format!("    acacia_test::engine::ProcessCountingAllocator::record_omission_reason({reason:?});\n")
        }
        None => String::new(),
    };
    let body = match target {
        TargetPlatform::Android => ANDROID_TEST_ENTRY.replace(OMISSION_PLACEHOLDER, &record_reason),
        TargetPlatform::Ios | TargetPlatform::IosSimulator => {
            IOS_TEST_ENTRY.replace(OMISSION_PLACEHOLDER, &record_reason)
        }
        TargetPlatform::Web => WEB_TEST_ENTRY.to_owned(),
        _ => DESKTOP_TEST_ENTRY.replace(OMISSION_PLACEHOLDER, &record_reason),
    };
    format!("{allocator}{body}")
}

const OMISSION_PLACEHOLDER: &str = "/*__ALLOCATOR_OMISSION__*/";

const WEB_TEST_ENTRY: &str = "#[used]\n\
    static RETAIN_RUNTIME_EXPORTS: fn() = acacia_runtime::retain_cdylib_exports;\n\
    pub use acacia_test_host::web::WebTestWorker;\n";

const DESKTOP_TEST_ENTRY: &str = r#"extern crate acacia_test;

fn main() {
/*__ALLOCATOR_OMISSION__*/    if let Err(error) = run() {
        eprintln!("acacia Player test host failed: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let values = acacia_runtime::launch_values(std::env::vars_os(), std::env::args_os())?;
    Ok(acacia_test_host::run_packaged_player(values)?)
}
"#;

const ANDROID_TEST_ENTRY: &str = r#"extern crate acacia_test;

#[unsafe(no_mangle)]
fn android_main(android_app: acacia_runtime::android::AndroidApp) {
/*__ALLOCATOR_OMISSION__*/    acacia_runtime::init_logging();
    acacia_runtime::android::prepare_temp_dir(&android_app);
    let values = acacia_runtime::android::launch_values(&android_app, std::env::vars_os());
    let data_dir = acacia_runtime::android::prepare_assets(&android_app, &values);
    let worker = std::thread::spawn(move || acacia_test_host::run_packaged_player_tcp(40123, data_dir, values));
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

#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_run_native() -> i32 {
/*__ALLOCATOR_OMISSION__*/    let result = std::panic::catch_unwind(|| {
        acacia_runtime::init_logging();
        let port = match std::env::var("ACACIA_TEST_PORT") {
            Ok(value) => value.parse::<u16>().map_err(|error| format!("invalid ACACIA_TEST_PORT: {error}"))?,
            Err(std::env::VarError::NotPresent) => 40123,
            Err(error) => return Err(error.to_string()),
        };
        let values = acacia_runtime::launch_values(std::env::vars_os(), std::env::args_os())
            .map_err(|error| error.to_string())?;
        acacia_test_host::run_packaged_player_tcp(port, None, values).map_err(|error| error.to_string())
    });
    match result {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => { eprintln!("acacia Player test host failed: {error}"); -1 }
        Err(_) => { eprintln!("acacia Player test host panicked"); -1 }
    }
}
"#;

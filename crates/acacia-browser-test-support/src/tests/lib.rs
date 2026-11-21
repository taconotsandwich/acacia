use super::*;

#[test]
fn every_launch_passes_the_credential_isolation_flags_whole() {
    let command = chrome::config(
        Path::new("chrome"),
        Path::new("profile"),
        &Launch::default(),
    );
    let args: Vec<_> = command.get_args().collect();
    for flag in CREDENTIAL_ISOLATION_ARGS {
        assert!(
            args.iter().any(|arg| *arg == *flag),
            "missing credential isolation flag {flag}"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn extra_features_preserve_hardware_webgpu() {
    let command = chrome::config(
        Path::new("chrome"),
        Path::new("profile"),
        &Launch {
            args: &["--enable-features=SharedArrayBuffer,Vulkan"],
            ..Launch::default()
        },
    );
    assert!(
        command
            .get_args()
            .any(|arg| arg == "--enable-features=Vulkan,SharedArrayBuffer")
    );
}

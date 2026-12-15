use super::*;
use std::process::ExitStatus;

#[cfg(unix)]
fn status(code: i32) -> ExitStatus {
    use std::os::unix::process::ExitStatusExt;
    ExitStatus::from_raw(code << 8)
}

#[cfg(windows)]
fn status(code: i32) -> ExitStatus {
    use std::os::windows::process::ExitStatusExt;
    ExitStatus::from_raw(code as u32)
}

fn output(code: i32, stdout: &str, stderr: &str) -> Output {
    Output {
        status: status(code),
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

#[test]
fn probe_command_reuses_the_verifier_gpu_adapter_recipe() {
    let root = Path::new("/checkout");
    let command = probe_command(root);
    assert_eq!(command.get_program(), "just");
    assert_eq!(command.get_current_dir(), Some(root));
    let args: Vec<_> = command.get_args().map(|arg| arg.to_str().unwrap()).collect();
    assert_eq!(args, ["probe::gpu-adapter-any"]);
}

#[test]
fn parse_probe_output_extracts_adapter_on_success_and_marks_exit_77_unavailable() {
    let ready = output(
        0,
        "",
        "   Compiling acacia-dev-probe v0.1.0\n\
             Finished `dev` profile\n\
              Running `target/debug/acacia-dev-probe gpu-adapter`\n\
         WARNING: radv is not a conformant Vulkan implementation, testing use only.\n\
         gpu adapter: 'AMD Radeon RX 9070 XT (RADV GFX1201)' on Vulkan, driver 109060100, class Discrete\n",
    );
    let parsed = parse_probe_output(&ready).unwrap();
    assert_eq!(
        parsed,
        GpuStatus::Available(
            "'AMD Radeon RX 9070 XT (RADV GFX1201)' on Vulkan, driver 109060100, class Discrete".to_string()
        )
    );
    assert!(parsed.has_gpu());
    assert_eq!(
        parsed.announce(),
        "==> GPU tests: on ('AMD Radeon RX 9070 XT (RADV GFX1201)' on Vulkan, driver 109060100, class Discrete)"
    );

    let unavailable = output(
        77,
        "",
        "required gpu-adapter capability is unavailable: class=adapter-unavailable\n\
         error: recipe `probe::gpu-adapter-any` failed with exit status 77\n",
    );
    let parsed = parse_probe_output(&unavailable).unwrap();
    assert_eq!(parsed, GpuStatus::Unavailable);
    assert!(!parsed.has_gpu());
    assert_eq!(parsed.announce(), "==> GPU tests: off (no usable GPU)");
}

#[test]
fn package_gpu_tracks_steps_adapter_announcements_and_labels() {
    let adapter = "'AMD Radeon RX 9070 XT (RADV GFX1201)' on Vulkan, driver 109060100, class Discrete";
    let host = GpuStatus::Available(adapter.to_string());

    let ran = host.for_package(vec!["gpu.a".to_string(), "gpu.b".to_string()], true);
    assert!(ran.gpu_tests_ran());
    assert_eq!(ran.adapter(), Some(adapter));
    assert_eq!(ran.steps(), ["gpu.a", "gpu.b"]);
    assert_eq!(ran.status_label(), "ran");
    assert_eq!(
        ran.announce_for("acacia-vfx").as_deref(),
        Some(
            "==> GPU tests: on for acacia-vfx ('AMD Radeon RX 9070 XT (RADV GFX1201)' on Vulkan, \
             driver 109060100, class Discrete; steps: gpu.a, gpu.b)"
        )
    );
    assert_eq!(ran.describe(), format!("gpu tests on {adapter}"));

    let none_uncounted = host.for_package(Vec::new(), true);
    assert!(!none_uncounted.gpu_tests_ran());
    assert_eq!(none_uncounted.adapter(), Some(adapter));
    assert!(none_uncounted.steps().is_empty());
    assert_eq!(none_uncounted.status_label(), "no-gpu-step-uncounted");
    assert_eq!(
        none_uncounted.announce_for("acacia-post").as_deref(),
        Some("==> GPU tests: none for acacia-post (gpu entries stay uncounted)")
    );
    assert_eq!(
        none_uncounted.describe(),
        format!("gpu tests off (no gpu-tier step for package; gpu entries uncounted; host {adapter})")
    );

    let none_plain = host.for_package(Vec::new(), false);
    assert!(!none_plain.gpu_tests_ran());
    assert_eq!(none_plain.adapter(), Some(adapter));
    assert!(none_plain.steps().is_empty());
    assert_eq!(none_plain.status_label(), "no-gpu-step");
    assert_eq!(
        none_plain.announce_for("acacia-math").as_deref(),
        Some("==> GPU tests: none for acacia-math")
    );
    assert_eq!(
        none_plain.describe(),
        format!("gpu tests off (no gpu-tier step for package; host {adapter})")
    );

    let no_host = GpuStatus::Unavailable.for_package(vec!["gpu.a".to_string()], true);
    assert!(!no_host.gpu_tests_ran());
    assert_eq!(no_host.adapter(), None);
    assert!(no_host.steps().is_empty());
    assert_eq!(no_host.status_label(), "no-host-gpu");
    assert_eq!(no_host.announce_for("acacia-vfx"), None);
    assert_eq!(no_host.describe(), "gpu tests off (no usable GPU)");
}

#[test]
fn parse_probe_output_rejects_broken_probe_and_missing_adapter_line() {
    let broken = output(
        1,
        "",
        "     Running `target/debug/acacia-dev-probe gpu-adapter`\n\
         gpu-adapter capability preflight failed: vulkan loader missing\n\
         error: recipe `probe::gpu-adapter-any` failed with exit status 1\n",
    );
    let error = parse_probe_output(&broken).unwrap_err();
    assert!(error.contains("probe::gpu-adapter-any failed"), "{error}");
    assert!(error.contains("vulkan loader missing"), "{error}");
    assert!(!error.contains("error: recipe"), "{error}");

    let silent = output(0, "", "    Finished `dev` profile\n");
    let error = parse_probe_output(&silent).unwrap_err();
    assert!(error.contains("without naming a GPU adapter"), "{error}");
}

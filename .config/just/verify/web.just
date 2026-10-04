# managed packed browser Player conformance
[group("test-framework"), group("all")]
[metadata("id=web.project-tests-managed", "timeout=7200", "host=unix-desktop", "kind=libtest")]
[env("CARGO_BUILD_JOBS", "3")]
[env("CARGO_INCREMENTAL", "0")]
web-project-tests-managed:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration managed_web_project::managed_cases_execute_in_the_browser_player_with_packed_assets -- --ignored --test-threads=1 --exact

# managed browser camera readback and retained PNG evidence
[group("test-framework"), group("all")]
[metadata("id=web.project-tests-managed-capture", "timeout=7200", "host=unix-desktop", "kind=libtest")]
[env("CARGO_BUILD_JOBS", "3")]
[env("CARGO_INCREMENTAL", "0")]
web-project-tests-managed-capture:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-test-runner --features build --test integration managed_web_project::managed_camera_frames_are_captured_in_the_browser_player -- --ignored --test-threads=1 --exact

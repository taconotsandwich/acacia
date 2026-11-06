# editor input route UX snapshot
[group("input"), group("dev-support-environment")]
[metadata("id=input.route-snapshot", "timeout=690", "host=dev-support-environment", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
input-route-snapshot: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor --features import-worker-fixtures --test integration ux_snapshots::input::input_route

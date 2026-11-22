# editor protocol replay unit tests
[private]
[group("replay"), group("dev-only-host")]
[metadata("id=replay.protocol-unit", "timeout=1350", "host=dev-only-host", "kind=libtest")]
replay-protocol-unit:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor protocol::tests:: --locked

# editor route registry contract tests
[private]
[group("replay"), group("any")]
[metadata("id=replay.route-registry-contract", "timeout=180", "host=any", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
replay-route-registry-contract:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-editor-protocol --test integration --locked -- registry_contract::

# editor route registry architecture tests
[private]
[group("replay"), group("any")]
[metadata("id=replay.route-registry-architecture", "timeout=180", "host=any", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
replay-route-registry-architecture:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-editor-protocol --test integration --locked -- registry_architecture::

# editor route inventory and replay UX snapshot
[private]
[group("replay"), group("dev-only-host")]
[metadata("id=replay.route-inventory-snapshot", "timeout=180", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
replay-route-inventory-snapshot: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor --features import-worker-fixtures --test integration ux_snapshots::routes::route_schema_and_session_replay --locked

# editor CLI replay tests
[private]
[group("replay"), group("dev-only-host")]
[metadata("id=replay.cli-session-log", "timeout=420", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
replay-cli-session-log: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-cli --features import-worker-fixtures editor::tests::session_log_records_replayable_requests_and_responses --locked

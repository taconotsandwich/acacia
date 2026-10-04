# editor protocol replay unit tests
[group("replay"), group("mac"), group("linux"), group("all")]
[metadata("id=replay.protocol-unit", "timeout=180", "host=unix-desktop", "kind=libtest")]
replay-protocol-unit:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor protocol::tests::

# editor route registry contract tests
[group("replay"), group("mac"), group("linux"), group("all")]
[metadata("id=replay.route-registry-contract", "timeout=180", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
replay-route-registry-contract:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-editor-protocol --test integration -- registry_contract::

# editor route registry architecture tests
[group("replay"), group("mac"), group("linux"), group("all")]
[metadata("id=replay.route-registry-architecture", "timeout=180", "kind=nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
replay-route-registry-architecture:
    env -u CARGO_BUILD_TARGET cargo nextest run -p acacia-editor-protocol --test integration -- registry_architecture::

# editor route inventory and replay UX snapshot
[group("replay"), group("mac"), group("linux"), group("all")]
[metadata("id=replay.route-inventory-snapshot", "timeout=180", "host=unix-desktop", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
replay-route-inventory-snapshot: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor --features import-worker-fixtures --test integration ux_snapshots::routes::route_schema_and_session_replay

# editor CLI replay tests
[group("replay"), group("mac"), group("linux"), group("all")]
[metadata("id=replay.cli-session-log", "timeout=180", "host=unix-desktop", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
replay-cli-session-log: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor-cli --features import-worker-fixtures editor::tests::session_log_records_replayable_requests_and_responses

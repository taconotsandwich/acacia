# editor protocol replay unit tests
[private, group("replay")]
[metadata("id=replay.protocol-unit", "timeout=1350", "host=dev-only-host", "kind=libtest")]
replay-protocol-unit:
    cargo test -p acacia-editor protocol::tests:: --locked --no-fail-fast

# editor route registry contract tests
[private, group("replay")]
[metadata("id=replay.route-registry-contract", "timeout=180", "host=any-dev-only-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
replay-route-registry-contract:
    cargo nextest run --no-fail-fast -p acacia-editor-protocol --test integration --locked -- registry_contract::

# editor route registry architecture tests
[private, group("replay")]
[metadata("id=replay.route-registry-architecture", "timeout=180", "host=any-dev-only-host", "kind=nextest", "needs=cargo-nextest")]
[env("NEXTEST_PROFILE", "acacia")]
[env("NEXTEST_USER_CONFIG_FILE", "none")]
replay-route-registry-architecture:
    cargo nextest run --no-fail-fast -p acacia-editor-protocol --test integration --locked -- registry_architecture::

# editor route inventory and replay UX snapshot
[private, group("replay")]
[metadata("id=replay.route-inventory-snapshot", "timeout=180", "host=dev-only-host", "resource=acacia-acceptance-bin", "kind=libtest")]
[metadata("packages=every")]
[metadata("fixtures=import-worker")]
replay-route-inventory-snapshot: import-fixture-worker
    cargo test -p acacia-acceptance --no-default-features --features acacia-graph,acacia-animation3d,acacia-navigation3d,acacia-terrain2d,acacia-tilemap3d,import-worker-fixtures --test integration route_registry::route_schema::route_schema_and_session_replay --locked

# editor CLI replay tests
[private, group("replay")]
[metadata("id=replay.cli-session-log", "timeout=420", "host=dev-only-host", "kind=libtest")]
[metadata("fixtures=import-worker")]
replay-cli-session-log: import-fixture-worker
    cargo test -p acacia-editor-cli --no-default-features --features editor-package-acacia-editor,import-worker-fixtures editor::tests::session_log_records_replayable_requests_and_responses --locked

# editor input route UX snapshot
[private, group("input")]
[metadata("id=input.route-snapshot", "timeout=690", "host=dev-only-host", "resource=acacia-acceptance-bin", "kind=libtest", "packages=acacia-editor,acacia-rendering3d")]
[metadata("fixtures=import-worker")]
input-route-snapshot: import-fixture-worker
    cargo test -p acacia-acceptance --no-default-features --features import-worker-fixtures,acacia-rendering3d --test integration editor_ux_snapshots::input::input_route --locked

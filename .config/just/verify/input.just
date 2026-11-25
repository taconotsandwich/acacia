# editor input route UX snapshot
[private, group("input")]
[metadata("id=input.route-snapshot", "timeout=690", "host=dev-only-host", "kind=libtest")]
[metadata("fixtures=import-worker")]
input-route-snapshot: import-fixture-worker
    cargo test -p acacia-editor --features import-worker-fixtures,test-support --test integration ux_snapshots::input::input_route --locked

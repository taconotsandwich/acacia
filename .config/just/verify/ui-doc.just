# UI document source and route UX snapshots
[private, group("ui-doc")]
[metadata("id=ui-doc.style-snapshot", "timeout=450", "host=dev-only-host", "resource=acacia-acceptance-bin", "kind=libtest", "packages=acacia-editor,acacia-rendering3d")]
[metadata("fixtures=import-worker")]
ui-doc-style-snapshot: import-fixture-worker
    cargo test -p acacia-acceptance --no-default-features --features import-worker-fixtures,acacia-ui,acacia-rendering3d --test integration ui_ux_snapshots:: --locked

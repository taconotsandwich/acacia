# UI document style and linked CSS UX snapshot
[private, group("ui-doc")]
[metadata("id=ui-doc.style-snapshot", "timeout=450", "host=dev-only-host", "kind=libtest")]
[metadata("fixtures=import-worker")]
ui-doc-style-snapshot: import-fixture-worker
    cargo test -p acacia-editor --features import-worker-fixtures,test-support --test integration ux_snapshots::ui_style::ui_document_style --locked

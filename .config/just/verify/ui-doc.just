# UI document style and linked CSS UX snapshot
[group("ui-doc"), group("mac"), group("linux"), group("all")]
[metadata("id=ui-doc.style-snapshot", "timeout=180", "host=unix-desktop", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
ui-doc-style-snapshot: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test -p acacia-editor --features import-worker-fixtures --test integration ux_snapshots::ui_style::ui_document_style

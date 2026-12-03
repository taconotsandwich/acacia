# acacia-package-editor-fixture

A package editor crate for the editor's tests: it embeds a UI document
and a tool icon the way an engine package's editor does, as package
`fixture-package`.

Package: `acacia-editor`. Zone: dev.

## Responsibilities

- Ships `editor-assets/panel.html` (with `editor-assets/panel.css`
  inlined) and `editor-assets/icons/stamp.png`, embedded with
  `acacia_editor_rs::package_asset!`.
- Registers one editor tool, `fixture-package.stamp`, whose icon is
  `package://fixture-package/icons/stamp.png`.

## Layout

| Module | Responsibility |
|---|---|
| `build.rs` | Calls `compile_package_editor_assets` for `fixture-package` over `editor-assets` |
| `src/lib.rs` | The two `package_asset!` lines and the `Stamp` tool (`#[editor_tool]`) |

## Key types

- `Stamp`: an empty `EditorTool`; only its registration matters.

## Invariants and decisions

1. The crate exists only to be linked by tests, which name its plugin
   `acacia_package_editor_fixture` and its `package://fixture-package/...`
   URIs.
2. `acacia-script-rs` is a direct dependency because `package_asset!`
   expands its `linkme` registration in this crate.

## Dependencies

- `acacia-editor-rs`, `acacia-script-rs` (`plugin`); build:
  `acacia-editor-build`.
- Dev-dependency of `acacia-editor-host` and `acacia-editor-app`.

## Testing

- No tests of its own: `breadth.acacia-package-editor-fixture` is in
  `ROWS_WITHOUT_TESTS`.
- Users: the `linked_extensions` and `thumbnails` tests of
  `acacia-editor-host` and the `editor_ui_documents` tests of
  `acacia-editor-app`.

## Entry points

- The linked registrations of `Stamp` and the two embedded assets.

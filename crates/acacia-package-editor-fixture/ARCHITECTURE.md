# acacia-package-editor-fixture

A package editor crate for the editor's tests: it embeds a UI document
and a tool icon the way an engine package's editor does, as package
`fixture-package`, and declares the editor extensions the tests of
linked package editor code drive.

Package: `acacia-editor`. Zone: dev.

## Responsibilities

- Ships `editor-assets/panel.html` (with `editor-assets/panel.css`
  inlined) and `editor-assets/icons/stamp.png`, embedded with
  `acacia_editor_rs::package_asset!`.
- Registers the editor tool `fixture-package.stamp`, whose icon is
  `package://fixture-package/icons/stamp.png`.
- Declares, through the `acacia-editor-rs` attributes, one of each kind
  of editor extension a package editor can have: load hooks, menus and
  shortcuts, tools, windows, gizmo drawers, component editors, field
  drawers, overlays, settings pages, build processors, asset
  postprocessors and an asset preview provider.

## Layout

| Module | Responsibility |
|---|---|
| `build.rs` | Calls `compile_package_editor_assets` for `fixture-package` over `editor-assets` |
| `src/lib.rs` | The two `package_asset!` lines and the `Stamp` tool (`#[editor_tool]`) |
| `src/record.rs` | The open project's files the extensions log to and read: `calls.txt`, `revision`, `fixture-parts` |
| `src/hooks.rs` | Load hooks, menus, a shortcut and their validators |
| `src/tools.rs` | The `fixture.paint`, `fixture.unavailable` and `fixture.camera` tools |
| `src/windows.rs` | The `fixture.window`, `fixture.capture` and `fixture.floating` windows, steered by `window-control` |
| `src/gizmos.rs` | Gizmo drawers for the `game::Turret` script |
| `src/inspectors.rs` | The `Game.Sentry` component editor |
| `src/processors.rs` | Build processors, asset postprocessors and their events, steered by `control` |
| `src/settings.rs` | The `Fixture/Live Settings` page |
| `src/previews.rs` | The `fixture.preview` asset preview provider, logging to `previews.txt` |
| `src/turret.rs` | The `Game.Turret` component editor and the `Game.RangeSliderAttribute` drawer |
| `src/drawers.rs` | Drawers for the `drawer_attributes::RangeSlider` and `Alternate` attributes |
| `src/palette.rs` | The `fixture.palette` window, which opens `PaletteSwatch` data |
| `src/probe.rs` | The `fixture.presentation-probe` window |
| `src/curve.rs` | The `fixture.curve` window over `assets/editor/curve.txt` |
| `src/overlays.rs` | The `fixture.stats` and `fixture.broken` overlays |
| `src/pages.rs` | The `Project/Acme`, `Preferences/Other` and `Preferences/Broken` pages, logging to `pages.log` |

## Key types

- `Stamp`: an empty `EditorTool`; only its registration matters.
- The extension types of each module are private; tests reach them by
  the ids and paths they declare.

## Invariants and decisions

1. The crate exists only to be linked by tests, which name its plugin
   `acacia_package_editor_fixture` and its `package://fixture-package/...`
   URIs.
2. `acacia-script-rs` is a direct dependency because `package_asset!`
   expands its `linkme` registration in this crate.
3. Every extension finds its files under the root of the project the
   editor has open, so each test steers and reads back the fixture
   through its own project directory.
4. A test turns on the parts it drives by naming them in the project's
   `fixture-parts`: `commands`, `tools`, `processors` and `overlays`.
   A part that is off still declares its extensions but logs nothing,
   refuses nothing and shows nothing, so the exact call logs of other
   tests hold.
5. `calls.txt` lines read `<revision>:<name>`. The revision is read from
   the project's `revision` file at a session's first line and kept
   until its `OnCodeUnloading`, so the calls of a session a reload
   retires keep its revision.
6. Each script type has at most one component editor here, and the
   drawers' attribute keys differ from every script a component editor
   is for, so one script never gets two GUIs.

## Dependencies

- `acacia-editor-rs`, `acacia-script-rs` (`plugin`), `acacia-ui-api`,
  `acacia-curve` (the curve window samples curves the way the animation
  runtime does); build: `acacia-editor-build`.
- Dev-dependency of `acacia-editor-host` and `acacia-editor-app`.

## Testing

- No tests of its own: `breadth.acacia-package-editor-fixture` is in
  `ROWS_WITHOUT_TESTS`.
- Users: the `linked_extensions`, `rust_extensions`, `asset_preview`
  and `thumbnails` tests of `acacia-editor-host`, and the
  `editor_ui_documents` tests and the `editor_ui` component GUI, curve,
  field drawer, window, presentation helper, settings and overlay tests
  of `acacia-editor-app`.

## Entry points

- The linked registrations of every module's extensions and the two
  embedded assets.

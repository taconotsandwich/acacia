//! An editor window's document in its dock panel, and the actions of that
//! document reaching the window's handlers.

use super::*;
use acacia_editor::{session::EditorSession, state::EditorState};
use acacia_editor_host::managed_editor::{
    fixture::{build_fixture_assembly, managed_editor_dir},
    presentation::EditorDeclarationSnapshot,
};
use acacia_editor_ui::{
    authoring::EditorAuthoring,
    dock::EditorDock,
    platform::{EditorPlatform, PlatformRequest},
};
use acacia_window::WindowMenus;

const PALETTE: &str = "fixture.palette";
const PALETTE_DOCUMENT: &str = "assets/editor/Palette.html";

/// The project's editor plugin: it registers the palette window, whose
/// `CreateGui` loads the palette document and answers its Apply button.
const PALETTE_WINDOW: &str = include_str!("managed_windows/palette_window.cs");

/// The palette document, in the project's Editor folder.
const PALETTE_MARKUP: &str = include_str!("managed_windows/Palette.html");

/// A data asset the palette declares it opens, the document the palette shows
/// for it, and a data asset of a type no window declares.
const SWATCH_ASSET: &str = "assets/editor/Swatch.acaciadata";
const SWATCH_DOCUMENT: &str = "assets/editor/Swatch.html";
const SWATCH_MARKUP: &str = include_str!("managed_windows/Swatch.html");
const OTHER_ASSET: &str = "assets/editor/Other.acaciadata";

#[derive(Clone, Copy)]
enum Backend {
    CoreClr,
    /// The palette `acacia-package-editor-fixture` declares.
    Linked,
}

impl Backend {
    /// The windows the backend's plugin declares besides the palette: the C#
    /// plugin declares the palette alone, the fixture package editor five more.
    fn other_windows(self) -> usize {
        match self {
            Self::CoreClr => 0,
            Self::Linked => 5,
        }
    }
}

/// An editor on a project whose editor plugin registers the palette
/// window, with the plugin's extensions loaded.
fn palette_editor(backend: Backend) -> ([tempfile::TempDir; 2], App, SessionThread, acacia_core::Entity) {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"palette\"\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-ui\"]\n",
    )
    .unwrap();
    std::fs::create_dir_all(project.path().join("assets/editor")).unwrap();
    std::fs::write(project.path().join(PALETTE_DOCUMENT), PALETTE_MARKUP).unwrap();
    std::fs::write(project.path().join(SWATCH_DOCUMENT), SWATCH_MARKUP).unwrap();
    let worker = std::path::PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("the editor UI recipe supplies the fixture worker"),
    );
    let imports = acacia_import::ProjectImportService::open_with_worker(
        project.path(),
        acacia_asset::RuntimeRole::Client,
        &acacia_asset::ImportTarget::editor(),
        &worker,
    )
    .unwrap();
    imports.import_all().unwrap();
    let mut editor = EditorState::default();
    editor.set_project("Palette", project.path().display().to_string(), "Loaded");
    for (asset, data_type) in [(SWATCH_ASSET, "PaletteSwatch"), (OTHER_ASSET, "OtherData")] {
        std::fs::write(project.path().join(asset), format!("type = \"{data_type}\"\n")).unwrap();
        acacia_editor::project::register_project_asset(&imports, &mut editor, asset).unwrap();
    }
    imports.shutdown().unwrap();
    let build = tempfile::tempdir().unwrap();
    let session = EditorSession::from_state(editor);
    let (mut app, thread, entity) = match backend {
        Backend::CoreClr => {
            let assembly = build_fixture_assembly(
                &managed_editor_dir(),
                build.path(),
                &[("PaletteWindow.cs", PALETTE_WINDOW)],
            );
            let (app, thread, entity) = service_fixture_with(session);
            thread
                .handle()
                .with_services(move |services| {
                    services
                        .reload_extensions(Some(&assembly))
                        .map(|_| ())
                        .map_err(|error| error.to_string())
                })
                .unwrap()
                .unwrap();
            (app, thread, entity)
        }
        Backend::Linked => {
            let (app, thread, entity) = linked_service_fixture_with(session);
            install_fixture_editor(&thread, project.path());
            (app, thread, entity)
        }
    };
    run_until_idle(&mut app);
    ([project, build], app, thread, entity)
}

/// Open the palette in the leaf that shows the viewport, the way choosing it
/// from the Window menu does, and return the panel's content rect within the
/// dock area.
///
/// The app hands the shell the dock frames and the declarations of each
/// session frame; this driver has no app, so it carries both over the way the
/// app does.
fn open_palette(app: &mut App, thread: &SessionThread) -> [f32; 4] {
    thread
        .handle()
        .with_services(|services| {
            services.dock().borrow_mut().open_or_select_panel(PALETTE);
            services.sync_extension_windows();
        })
        .unwrap();
    show_palette(app, thread)
}

/// Bring the palette the session has opened into the leaf that shows the
/// viewport, and return the panel's content rect within the dock area.
fn show_palette(app: &mut App, thread: &SessionThread) -> [f32; 4] {
    let declarations = thread
        .handle()
        .with_services(|services| EditorDeclarationSnapshot::from_services(services))
        .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    let mut editor_dock = app.world.resource_mut::<EditorDock>();
    let frame = editor_dock.frames.get_mut(&0).unwrap();
    let leaf = frame
        .leaves
        .iter_mut()
        .find(|leaf| leaf.selected_panel == "viewport")
        .unwrap();
    leaf.selected_panel = PALETTE.into();
    leaf.selected_panel_known = false;
    let rect = [
        leaf.x,
        leaf.y + acacia_editor_theme::TAB_HEIGHT,
        leaf.w,
        leaf.h - acacia_editor_theme::TAB_HEIGHT,
    ];
    run_until_idle(app);
    rect
}

/// The window's `CreateGui` loads `Editor/Palette.html`. Its panel shows that
/// document on a canvas of its own inside the panel, and a click on its Apply
/// button runs the window's handler on the session thread within the frame
/// that raised it: what the handler presents shows in that same frame.
#[test]
fn managed_window_document_shows_in_its_panel_and_click_reaches_handler_in_the_same_frame() {
    window_document_in_the_same_frame(Backend::CoreClr);
}

#[test]
fn linked_window_document_shows_in_its_panel_and_click_reaches_handler_in_the_same_frame() {
    window_document_in_the_same_frame(Backend::Linked);
}

fn window_document_in_the_same_frame(backend: Backend) {
    let _turn = managed_session_turn();
    let (dirs, mut app, thread, entity) = palette_editor(backend);
    let panel = open_palette(&mut app, &thread);
    let view = app
        .world
        .resource::<EditorAuthoring>()
        .declarations
        .windows
        .iter()
        .find(|window| window.id == PALETTE)
        .cloned()
        .unwrap();
    assert_eq!(view.error, None);
    assert_eq!(view.document.as_deref(), Some(PALETTE_DOCUMENT));

    let (canvas, status, center) = {
        let store = app.world.resource::<UIDocumentStore>();
        let shell = store.get(entity).unwrap();
        let area = acacia_ui_mount::presentation_element_rect(
            &app.world,
            shell,
            shell.element_handle(&app.world, "dock-area").unwrap(),
        )
        .unwrap();
        let (canvas, document) = store
            .iter()
            .find(|(canvas, document)| {
                **canvas != entity && document.element_handle(&app.world, "palette-apply").is_some()
            })
            .unwrap_or_else(|| panic!("no canvas presents {PALETTE_DOCUMENT} in its panel"));
        let apply = document.element_handle(&app.world, "palette-apply").unwrap();
        let status = document.element_handle(&app.world, "palette-status").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, status).as_deref(),
            Ok("idle")
        );
        let bounds = acacia_ui_mount::presentation_element_rect(&app.world, document, apply).unwrap();
        let (left, top) = (area.x + panel[0], area.y + panel[1]);
        assert!(
            bounds.x >= left
                && bounds.y >= top
                && bounds.x + bounds.width.get() <= left + panel[2]
                && bounds.y + bounds.height.get() <= top + panel[3],
            "the palette's Apply button lies inside its panel: {bounds:?} in {panel:?} at {left},{top}"
        );
        (
            *canvas,
            status,
            [
                bounds.x + bounds.width.get() / 2.0,
                bounds.y + bounds.height.get() / 2.0,
            ],
        )
    };

    window_focus(&mut app, true);
    pointer_frame(&mut app, center, true);
    pointer_frame(&mut app, center, false);
    let focused_repaints = thread
        .handle()
        .with_services(|services| services.extension_window_content(PALETTE).unwrap().repaints)
        .unwrap();
    assert_eq!(focused_repaints, 1, "the dock pointer focus ran OnFocus once");
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(canvas).unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, status).as_deref(),
            Ok("applied"),
            "the release frame ran the handler and presented its change"
        );
    }
    thread
        .handle()
        .with_services(|services| {
            services.dock().borrow_mut().open_or_select_panel("viewport");
            services.sync_extension_windows();
        })
        .unwrap();
    app.world
        .resource_mut::<EditorDock>()
        .frames
        .get_mut(&0)
        .unwrap()
        .leaves
        .iter_mut()
        .find(|leaf| leaf.selected_panel == PALETTE)
        .unwrap()
        .selected_panel = "viewport".into();
    run_until_idle(&mut app);
    open_palette(&mut app, &thread);
    assert_eq!(
        acacia_ui_mount::presentation_text(
            &app.world,
            app.world.resource::<UIDocumentStore>().get(canvas).unwrap(),
            status
        )
        .as_deref(),
        Ok("applied"),
        "hiding a tab keeps its retained document"
    );

    let assembly = dirs[1].path().join("bin/Debug/net10.0/acacia_editor_host_fixture.dll");
    let project = dirs[0].path().to_owned();
    let declarations = thread
        .handle()
        .with_services(move |services| {
            match backend {
                Backend::CoreClr => {
                    services.reload_extensions(Some(assembly.as_path())).unwrap();
                }
                Backend::Linked => acacia_editor_host::editor_services::fixture::install_linked_editors(
                    services,
                    &project,
                    &[FIXTURE_PLUGIN],
                ),
            }
            services.sync_extension_windows();
            EditorDeclarationSnapshot::from_services(services)
        })
        .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    run_until_idle(&mut app);
    let store = app.world.resource::<UIDocumentStore>();
    let (reloaded_canvas, reloaded) = store
        .iter()
        .find(|(_, document)| document.element_handle(&app.world, "palette-status").is_some())
        .unwrap();
    assert_ne!(*reloaded_canvas, canvas, "new window instances own new canvases");
    assert_eq!(
        acacia_ui_mount::presentation_text(
            &app.world,
            reloaded,
            reloaded.element_handle(&app.world, "palette-status").unwrap(),
        )
        .as_deref(),
        Ok("idle")
    );
    let new = acacia_ui_mount::presentation_element_rect(
        &app.world,
        reloaded,
        reloaded.element_handle(&app.world, "palette-new").unwrap(),
    )
    .unwrap();
    let center = [new.x + new.width.get() / 2.0, new.y + new.height.get() / 2.0];
    let reloaded_canvas = *reloaded_canvas;
    let reloaded_status = reloaded.element_handle(&app.world, "palette-status").unwrap();
    let apply = acacia_ui_mount::presentation_element_rect(
        &app.world,
        reloaded,
        reloaded.element_handle(&app.world, "palette-apply").unwrap(),
    )
    .unwrap();
    let apply_center = [apply.x + apply.width.get() / 2.0, apply.y + apply.height.get() / 2.0];
    drop(store);
    if matches!(backend, Backend::Linked) {
        pointer_frame(&mut app, apply_center, true);
        pointer_frame(&mut app, apply_center, false);
        assert_eq!(
            acacia_ui_mount::presentation_text(
                &app.world,
                app.world.resource::<UIDocumentStore>().get(reloaded_canvas).unwrap(),
                reloaded_status
            )
            .as_deref(),
            Ok("applied:2"),
            "reload restores fields and dispatches only the new action subscription"
        );
    }
    pointer_frame(&mut app, center, true);
    pointer_frame(&mut app, center, false);
    let declarations = thread
        .handle()
        .with_services(|services| EditorDeclarationSnapshot::from_services(services))
        .unwrap();
    let palettes = declarations
        .windows
        .iter()
        .filter(|view| view.declaration_id == PALETTE)
        .count();
    assert_eq!(palettes, 2, "a window opened by an action reaches its dock panel");
    assert_eq!(
        declarations.windows.len() - palettes,
        backend.other_windows(),
        "the action opens no window but the palette"
    );
    assert!(declarations.windows.iter().all(|view| view.error.is_none()));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Choose Open from the asset browser's context menu of `asset`.
fn open_from_asset_menu(app: &mut App, entity: acacia_core::Entity, asset: &str) {
    asset_actions::context(app, entity, Some(asset));
    let request = app
        .world
        .resource_mut::<WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap();
    assert!(app.world.resource_mut::<WindowMenus>().finish_context(
        request.window,
        request.id,
        Ok(Some("asset-open".into()))
    ));
    run_until_idle(app);
}

/// Open from the asset menu hands an asset the palette declares to the palette:
/// the window opens for it and loads its document, and once that document is
/// mounted the same window answers the asset again. An asset no window declares
/// still opens in the operating system.
#[test]
fn managed_window_opens_the_asset_it_declares() {
    window_opens_the_asset_it_declares(Backend::CoreClr);
}

#[test]
fn linked_window_opens_the_asset_it_declares() {
    window_opens_the_asset_it_declares(Backend::Linked);
}

fn window_opens_the_asset_it_declares(backend: Backend) {
    let _turn = managed_session_turn();
    let (_dirs, mut app, thread, entity) = palette_editor(backend);
    app.world.resource_mut::<WindowMenus>().set_native(true);
    run_until_idle(&mut app);
    let snapshot = thread.handle().read().snapshot;
    let asset_id = |path: &str| {
        snapshot
            .assets
            .iter()
            .find(|asset| asset.path == path)
            .unwrap()
            .id
            .clone()
    };
    let (swatch, other) = (asset_id(SWATCH_ASSET), asset_id(OTHER_ASSET));
    let window = |thread: &SessionThread| {
        thread
            .handle()
            .with_services(|services| services.extension_window_content(PALETTE).unwrap())
            .unwrap()
    };

    open_from_asset_menu(&mut app, entity, &other);
    assert!(
        matches!(
            app.world.resource_mut::<EditorPlatform>().requests.pop(),
            Some(PlatformRequest::AssetSource { relative, reveal: false, .. }) if relative == OTHER_ASSET
        ),
        "an asset no window declares opens in the operating system"
    );

    open_from_asset_menu(&mut app, entity, &swatch);
    assert!(
        app.world.resource::<EditorPlatform>().requests.is_empty(),
        "a declared asset does not reach the operating system"
    );
    let opened = window(&thread);
    assert_eq!(opened.document.as_deref(), Some(SWATCH_DOCUMENT));
    assert_eq!(opened.repaints, 1);
    show_palette(&mut app, &thread);
    let status = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let (_, document) = store
            .iter()
            .find(|(_, document)| document.element_handle(&app.world, "swatch-status").is_some())
            .unwrap_or_else(|| panic!("no canvas presents {SWATCH_DOCUMENT} in its panel"));
        let status = document.element_handle(&app.world, "swatch-status").unwrap();
        acacia_ui_mount::presentation_text(&app.world, document, status).unwrap()
    };
    assert_eq!(status(&app), "idle", "the window's document mounts");

    open_from_asset_menu(&mut app, entity, &swatch);
    let answered = window(&thread);
    assert_eq!(answered.instance, opened.instance, "the open window answers");
    assert_eq!(answered.repaints, 2);
    assert_eq!(status(&app), format!("{swatch} {SWATCH_ASSET}"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

const REMOUNT_FIRST: &str = concat!(
    r#"<!DOCTYPE html><html><body style="display:flex;flex-direction:column;width:100%;height:100%">"#,
    r#"<button id="remount-swap" style="width:120px;height:32px">Swap</button>"#,
    r#"<label id="first-label">first</label>"#,
    r#"</body></html>"#,
);

const REMOUNT_SECOND: &str = concat!(
    r#"<!DOCTYPE html><html><body style="display:flex;flex-direction:column;width:100%;height:100%">"#,
    r#"<label id="remount-result">pending</label>"#,
    r#"</body></html>"#,
);

const REMOUNT_WINDOW: &str = r#"
using System;
using Acacia.Editor;
using Acacia.Editor.Windows;
using Acacia.Engine.UI;

[EditorWindow("fixture.remount-probe", Title = "Remount", Category = "Tools", Dock = DockArea.Right)]
public sealed class RemountProbeWindow : EditorWindow
{
    private int _mounts;
    private EditorDocument? _firstDoc;
    private UIDocumentInstanceId _firstInstance;
    private EditorElement? _firstLabel;

    protected override void CreateGui(EditorGui gui)
    {
        gui.Load("assets/editor/First.html");
        gui.Mounted += doc =>
        {
            _mounts++;
            if (_mounts == 1)
            {
                _firstDoc = doc;
                _firstInstance = doc.DocumentInstance;
                _firstLabel = doc.GetElementById("first-label");
                return;
            }
            var sameCanvas = doc.Canvas == _firstDoc!.Canvas;
            var newInstance = doc.DocumentInstance != _firstInstance && doc.DocumentInstance.Value != 0;
            var staleIsMountedFalse = !_firstDoc.IsMounted;
            var staleInstanceKept = _firstDoc.DocumentInstance == _firstInstance;
            var lookupFailed = ThrowsRemounted(() => _firstDoc.GetElementById("first-label"));
            var readFailed = ThrowsRemounted(() => _firstLabel!.GetBoundingClientRect());
            var writeFailed = ThrowsRemounted(() => _firstLabel!.SetTextContent("stale"));
            var classFailed = ThrowsRemounted(() => _firstLabel!.ClassList.Add("stale"));
            var styleFailed = ThrowsRemounted(() => _firstLabel!.Style.SetProperty("color", "red"));
            var ok = sameCanvas && newInstance && staleIsMountedFalse && staleInstanceKept
                && lookupFailed && readFailed && writeFailed && classFailed && styleFailed;
            doc.GetElementById("remount-result")?.SetTextContent(ok ? $"mounts:{_mounts}" : $"bad:{_mounts}");
        };
        gui.OnAction("remount-swap", action =>
        {
            if (action.EventType != "click") return;
            gui.Load("assets/editor/Second.html");
            gui.RequestRepaint();
        });
    }

    private static bool ThrowsRemounted(Action action)
    {
        try
        {
            action();
            return false;
        }
        catch (InvalidOperationException error)
        {
            return error.Message.Contains("remounted", StringComparison.OrdinalIgnoreCase);
        }
    }
}
"#;

#[test]
fn managed_window_remounted_document_and_element_throw_on_same_canvas_swap() {
    let _turn = managed_session_turn();
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"remount\"\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-ui\"]\n",
    )
    .unwrap();
    std::fs::create_dir_all(project.path().join("assets/editor")).unwrap();
    std::fs::write(project.path().join("assets/editor/First.html"), REMOUNT_FIRST).unwrap();
    std::fs::write(project.path().join("assets/editor/Second.html"), REMOUNT_SECOND).unwrap();
    let worker = std::path::PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("the editor UI recipe supplies the fixture worker"),
    );
    let imports = acacia_import::ProjectImportService::open_with_worker(
        project.path(),
        acacia_asset::RuntimeRole::Client,
        &acacia_asset::ImportTarget::editor(),
        &worker,
    )
    .unwrap();
    imports.import_all().unwrap();
    imports.shutdown().unwrap();

    let build = tempfile::tempdir().unwrap();
    let (_, session) = acacia_editor_host::project_init::open_project(project.path()).unwrap();
    let assembly = build_fixture_assembly(
        &managed_editor_dir(),
        build.path(),
        &[("RemountWindow.cs", REMOUNT_WINDOW)],
    );
    let (mut app, thread, entity) = service_fixture_with(session);
    thread
        .handle()
        .with_services(move |services| {
            services
                .reload_extensions(Some(&assembly))
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
        .unwrap()
        .unwrap();
    run_until_idle(&mut app);

    let window_id = "fixture.remount-probe";
    let declarations = thread
        .handle()
        .with_services(move |services| {
            services.dock().borrow_mut().open_or_select_panel(window_id);
            services.sync_extension_windows();
            EditorDeclarationSnapshot::from_services(services)
        })
        .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    let mut editor_dock = app.world.resource_mut::<EditorDock>();
    let frame = editor_dock.frames.get_mut(&0).unwrap();
    let leaf = frame
        .leaves
        .iter_mut()
        .find(|leaf| leaf.selected_panel == "viewport")
        .unwrap();
    leaf.selected_panel = window_id.into();
    leaf.selected_panel_known = false;
    drop(editor_dock);
    run_until_idle(&mut app);
    window_focus(&mut app, true);
    run_until_idle(&mut app);

    let (canvas, swap_btn) = {
        let store = app.world.resource::<UIDocumentStore>();
        store
            .iter()
            .find_map(|(canvas, document)| {
                (*canvas != entity)
                    .then(|| {
                        document
                            .element_handle(&app.world, "remount-swap")
                            .map(|el| (*canvas, el))
                    })
                    .flatten()
            })
            .expect("First.html mounted on window canvas")
    };
    let rect = {
        let store = app.world.resource::<UIDocumentStore>();
        acacia_ui_mount::presentation_element_rect(&app.world, store.get(canvas).unwrap(), swap_btn).unwrap()
    };
    let center = [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0];
    pointer_frame(&mut app, center, true);
    pointer_frame(&mut app, center, false);
    run_until_idle(&mut app);

    let declarations = thread
        .handle()
        .with_services(|services| EditorDeclarationSnapshot::from_services(services))
        .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    run_until_idle(&mut app);
    run_until_idle(&mut app);

    let text = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(canvas).expect("same canvas still mounted");
        let result = document
            .element_handle(&app.world, "remount-result")
            .expect("Second.html mounted on the same canvas");
        acacia_ui_mount::presentation_text(&app.world, document, result).unwrap()
    };
    assert_eq!(
        text, "mounts:2",
        "replacing a window's document on the same canvas must fire Mounted twice total and reject stale handles"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

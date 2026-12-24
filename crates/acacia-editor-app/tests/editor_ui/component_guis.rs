//! A C# component editor's inspector GUI in its component's section of the
//! Inspector, and the actions of its document reaching the editor's handlers.

use super::*;
use acacia_editor::{
    presentation::inspector::component_gui_row_key,
    session::{ComponentEditorSection, EditorSession},
    state::{EditorState, Node, NodeDimension, ScriptBehaviorEntry},
};
use acacia_editor_host::managed_editor::fixture::{build_fixture_assembly, managed_editor_dir};

const TURRET_DOCUMENT: &str = "assets/editor/Turret.html";

/// The project's script and its editor: the editor's `CreateInspectorGui`
/// loads the turret document, without the default rows, and answers its
/// Fire button.
const TURRET_EDITOR: &str = include_str!("component_guis/turret_editor.cs");

/// The turret document, 96 pixels tall.
const TURRET_MARKUP: &str = include_str!("component_guis/Turret.html");

/// An editor on a project whose C# code declares the turret script and its
/// editor, with the code's extensions loaded and the Inspector showing the
/// one node that carries the script.
fn turret_editor() -> ([tempfile::TempDir; 2], App, SessionThread, acacia_core::Entity) {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"turret\"\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-ui\"]\n",
    )
    .unwrap();
    std::fs::create_dir_all(project.path().join("assets/editor")).unwrap();
    std::fs::write(project.path().join(TURRET_DOCUMENT), TURRET_MARKUP).unwrap();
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
    let assembly = build_fixture_assembly(
        &managed_editor_dir(),
        build.path(),
        &[("TurretEditor.cs", TURRET_EDITOR)],
    );
    let mut editor = EditorState::default();
    editor.set_project("Turret", project.path().display().to_string(), "Loaded");
    let mut behavior = ScriptBehaviorEntry::managed("Game.Turret", "Turret", 1, 0, NodeDimension::General).unwrap();
    let mut count = acacia_api_desc::FieldDescriptor::new("Count", acacia_api_desc::FieldType::I32);
    count.default_value = Some(acacia_api_desc::DescriptorValue(0.into()));
    behavior.descriptor.fields.push(count);
    editor.set_script_behavior_manifest(vec![behavior], None);
    editor.set_nodes(vec![Node::new("turret", "Turret")]);
    editor.select_node("turret");
    let mut session = EditorSession::from_state(editor);
    let attached = session.attach_script_to_node("turret", "Game.Turret");
    assert!(attached.is_success(), "{attached:?}");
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
    // The session thread's tick has the editors build the GUIs of the
    // sections the Inspector shows; this driver runs no ticks, so it asks
    // for them the way the tick does.
    thread
        .handle()
        .with_services(|services| services.sync_component_editor_guis())
        .unwrap();
    run_until_idle(&mut app);
    ([project, build], app, thread, entity)
}

/// The turret editor's `CreateInspectorGui` loads its document. The
/// script's section shows that document on a canvas of its own, in place of
/// the section's default rows, and the row takes the document's height; a
/// click on its Fire button runs the editor's handler, whose change shows.
#[test]
fn component_editor_document_shows_in_its_section_and_click_reaches_handler() {
    let _turn = managed_session_turn();
    let (_dirs, mut app, thread, entity) = turret_editor();
    let section = ComponentEditorSection {
        node_id: "turret".into(),
        node_ids: vec!["turret".into()],
        component_type: "script://GameAssembly/Game.Turret".into(),
        field: None,
    };
    let rows = fields::panel(&thread).rows;
    let gui = rows
        .iter()
        .find(|row| row.editor_kind == "component-gui")
        .unwrap_or_else(|| panic!("the turret section shows its editor's GUI: {rows:?}"))
        .clone();
    assert_eq!(gui.key, component_gui_row_key(&section.id()));
    assert_eq!(gui.value, TURRET_DOCUMENT);
    assert!(
        !rows
            .iter()
            .any(|row| row.component == gui.component && row.field_key == "Count"),
        "the GUI leaves out the default rows: {rows:?}"
    );

    click_document(&mut app, entity, &gui);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

pub(super) fn click_document(
    app: &mut App,
    entity: acacia_core::Entity,
    gui: &acacia_editor::presentation::inspector::InspectorRow,
) {
    let host = fields::element(app, entity, gui, "field-gui");
    let (canvas, status, center) = {
        let store = app.world.resource::<UIDocumentStore>();
        let shell = store.get(entity).unwrap();
        let slot = acacia_ui_mount::presentation_element_rect(&app.world, shell, host).unwrap();
        let (canvas, document) = store
            .iter()
            .find(|(canvas, document)| {
                **canvas != entity && document.element_handle(&app.world, "turret-fire").is_some()
            })
            .unwrap_or_else(|| panic!("no canvas presents {TURRET_DOCUMENT} in its section"));
        assert_eq!(slot.height.get(), 96.0, "the GUI's element takes the document's height");
        let fire = document.element_handle(&app.world, "turret-fire").unwrap();
        let status = document.element_handle(&app.world, "turret-status").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, status).as_deref(),
            Ok("idle")
        );
        let bounds = acacia_ui_mount::presentation_element_rect(&app.world, document, fire).unwrap();
        assert!(
            bounds.x >= slot.x
                && bounds.y >= slot.y
                && bounds.x + bounds.width.get() <= slot.x + slot.width.get()
                && bounds.y + bounds.height.get() <= slot.y + slot.height.get(),
            "the Fire button lies inside its section: {bounds:?} in {slot:?}"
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

    window_focus(app, true);
    click_at(app, center);
    let store = app.world.resource::<UIDocumentStore>();
    assert_eq!(
        acacia_ui_mount::presentation_text(&app.world, store.get(canvas).unwrap(), status).as_deref(),
        Ok("fired"),
        "the click ran the editor's handler and presented its change"
    );
    drop(store);
}

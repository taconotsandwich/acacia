use acacia_app::App;
use acacia_editor_host::{
    editor_services::{EditorServiceInputs, EditorServices},
    managed_editor::presentation::EditorDeclarationSnapshot,
    session_thread::SessionThread,
    viewport_contract::ViewportRenderer,
};
use acacia_editor_ui::{authoring::EditorAuthoring, dock::EditorDock};

pub(crate) fn linked_thread(session: acacia_editor::session::EditorSession) -> SessionThread {
    SessionThread::spawn_services(move || {
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(session)),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: Some(acacia_editor_host::world_view::WorldViews {
                viewport: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                thumbnails: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            }),
            logs,
        })
        .map(|services| {
            services.with_linked_editors(std::rc::Rc::new(
                acacia_editor_rs::LinkedEditorSession::default(),
            ))
        })
    })
    .unwrap()
}

pub(crate) fn carry_declarations(app: &mut App, thread: &SessionThread) {
    app.world.resource_mut::<EditorAuthoring>().declarations = thread
        .handle()
        .with_services(|services| EditorDeclarationSnapshot::from_services(services))
        .unwrap();
}

pub(crate) fn show_window_over(
    app: &mut App,
    thread: &SessionThread,
    over: &str,
    window: &'static str,
) {
    let declarations = thread
        .handle()
        .with_services(move |services| {
            services.dock().borrow_mut().open_or_select_panel(window);
            services.sync_extension_windows();
            EditorDeclarationSnapshot::from_services(services)
        })
        .unwrap();
    let view = declarations
        .windows
        .iter()
        .find(|view| view.id == window)
        .cloned()
        .unwrap();
    assert_eq!(view.error, None);
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    let leaf = app
        .world
        .resource_mut::<EditorDock>()
        .frames
        .get_mut(&0)
        .unwrap()
        .leaves
        .iter_mut()
        .find(|leaf| leaf.selected_panel == over)
        .unwrap();
    leaf.selected_panel = window.into();
    leaf.selected_panel_known = false;
}

use acacia_editor::{presentation::preview::UiDocumentPreviewMode, state::EditorPanelSnapshot};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_editor_ui::panels::{
    ASSET_CREATE_ITEMS, AssetCreateItems, SHELL_PANELS, ShellPanel, ShellPanelProvider,
};
use acacia_ui::script::{UiActionEvent, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::{UiDocumentInstanceId, UiEventId, UiEventPhase};

#[derive(Clone)]
struct GameUi;

#[linkme::distributed_slice(SHELL_PANELS)]
static PANEL: ShellPanelProvider = ShellPanelProvider {
    package: "acacia-ui",
    create: || Box::new(GameUi),
};

#[linkme::distributed_slice(ASSET_CREATE_ITEMS)]
static ASSETS: AssetCreateItems = AssetCreateItems {
    package: "acacia-ui",
    items: |snapshot| {
        if acacia_editor::project_capabilities::editor_package_capabilities_for_project(
            std::path::Path::new(&snapshot.project_path),
        )
        .can_create_ui_document
        {
            vec![("asset:ui-document".into(), "New UI Document".into())]
        } else {
            Vec::new()
        }
    },
};

impl ShellPanel for GameUi {
    fn clone_panel(&self) -> Box<dyn ShellPanel> {
        Box::new(self.clone())
    }

    fn dock_panel(&self) -> &'static str {
        "asset-preview"
    }

    fn handle_preview(
        &mut self,
        event: &UiActionEvent,
        _: [f32; 4],
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if event.what() != (UiEventId::Command, UiEventPhase::End) {
            return None;
        }
        let mode = match event.authored_id() {
            "preview-mode-document" => UiDocumentPreviewMode::Document,
            "preview-mode-overlay" => UiDocumentPreviewMode::Overlay,
            "preview-mode-camera2d" => UiDocumentPreviewMode::Camera2D,
            "preview-mode-world2d" => UiDocumentPreviewMode::World2D,
            _ => return None,
        };
        session.with_session(move |session| session.presentation_mut().ui_preview_mode = mode)?;
        session.with_services(|services| services.render().request_asset_preview(3));
        Some(Ok(()))
    }

    fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        _: u32,
        snapshot: &EditorPanelSnapshot,
        _: &acacia_editor_ui::elements::Elements,
        _: &mut UiCollectionRows,
    ) {
        for mode in [
            UiDocumentPreviewMode::Document,
            UiDocumentPreviewMode::Overlay,
            UiDocumentPreviewMode::Camera2D,
            UiDocumentPreviewMode::World2D,
        ] {
            acacia_editor_ui::presentation::text(
                commands,
                document,
                &format!("preview-mode-{}", mode.key()),
                if snapshot.presentation.ui_preview_mode == mode {
                    "active"
                } else {
                    ""
                },
            );
        }
    }
}

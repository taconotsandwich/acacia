use acacia_editor::{
    presentation::{asset_structure::AssetStructurePanel, assets::selected_asset, preview::UiDocumentPreviewMode},
    state::{DropPosition, EditorPanelSnapshot},
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_editor_ui::{
    elements::Elements,
    panels::{ASSET_CREATE_ITEMS, AssetCreateItems, SHELL_PANELS, ShellPanel, ShellPanelProvider},
    surfaces::EditorSurfaces,
    ui_designer::{UiDesignerBridge, UiDesignerElementBox},
};
use acacia_ui_api::{
    UiActionModifiers, UiActionPayloadData, UiDocumentInstanceId, UiElementId, UiEventId, UiEventPhase,
    UiLengthPercentage, UiPointerButton, UiPropertyValue, UiPropertyValueData,
};
use acacia_ui_script::{UiActionEvent, UiCollectionRows, UiPresentationCommands, UiPresentationSnapshot};
use acacia_window::{PRIMARY_WINDOW_ID, WindowInputFrames, Windows};

use crate::authoring_source::{is_ui_document_asset, ui_document_source_path};
use crate::designer::{
    DesignerCommit, DesignerController, DesignerDropPosition, DesignerModifiers, DesignerOverlay, DesignerPressAction,
    StageTransform, find_element,
};
use crate::presentation::preview::ui_document_canvas_preview_settings;
use crate::session::UiEditing;

mod designer;

#[derive(Clone, Default)]
struct GameUi {
    controller: DesignerController,
    active: bool,
    stage: Option<StageTransform>,
    selected_asset_id: String,
    selected_id: String,
    preview_mode: Option<UiDocumentPreviewMode>,
    overlay: DesignerOverlay,
    needs_world_sync: bool,
    last_request_key: (bool, String, [f32; 2]),
    /// Keeps the committed rect visible across the 1-frame reimport/relayout gap
    /// until `snapshot.generation` advances to the freshly mounted `.html`.
    pending_commit: Option<(String, [f32; 4], u64)>,
}

#[linkme::distributed_slice(SHELL_PANELS)]
static PANEL: ShellPanelProvider = ShellPanelProvider {
    package: "acacia-ui",
    create: || Box::new(GameUi::default()),
};

#[linkme::distributed_slice(ASSET_CREATE_ITEMS)]
static ASSETS: AssetCreateItems = AssetCreateItems {
    package: "acacia-ui",
    items: |snapshot| {
        if acacia_editor::project_capabilities::editor_package_capabilities_for_project(std::path::Path::new(
            &snapshot.project_path,
        ))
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

    fn cancel(&mut self, _session: &SessionHandle) -> Result<bool, String> {
        let cancelled = self.controller.cancel();
        self.overlay = DesignerOverlay::default();
        self.pending_commit = None;
        Ok(cancelled)
    }

    fn keyboard(
        &mut self,
        frames: &WindowInputFrames,
        windows: Option<&Windows>,
        _snapshot: &UiPresentationSnapshot,
        _session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if !self.controller.is_dragging() {
            return None;
        }
        let ids: Vec<_> = windows
            .map(|windows| windows.ids().collect())
            .unwrap_or_else(|| vec![PRIMARY_WINDOW_ID]);
        let escaped = ids.into_iter().any(|window| {
            frames.get(window).is_some_and(|frame| {
                frame
                    .key_presses()
                    .iter()
                    .any(|key| key.control_path == "Keyboard/Escape")
            })
        });
        if !escaped {
            return None;
        }
        self.controller.cancel();
        self.overlay.live_selection_rect = None;
        self.overlay.live_drop_rect = None;
        self.overlay.cursor = "default";
        Some(Ok(()))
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

    fn handle_preview_with_surfaces(
        &mut self,
        event: &UiActionEvent,
        bounds: [f32; 4],
        surfaces: &mut EditorSurfaces,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if let Some(result) = self.handle_preview(event, bounds, session) {
            return Some(result);
        }
        if !self.active || event.authored_id() != "asset-preview-input" {
            return None;
        }
        let stage = self.stage?;

        // Always let `AssetPreview` observe hover enter/exit so wheel zoom works.
        if matches!(
            event.what(),
            (UiEventId::Hover, UiEventPhase::Start | UiEventPhase::End)
        ) {
            if event.what() == (UiEventId::Hover, UiEventPhase::End) && !self.controller.is_dragging() {
                self.overlay.hover_id = None;
                self.overlay.cursor = "default";
                sync_overlay_to_request(surfaces, &self.overlay);
            }
            return None;
        }

        if matches!(
            event.what(),
            (UiEventId::Press, UiEventPhase::Cancel)
                | (UiEventId::Focus, UiEventPhase::End)
                | (UiEventId::Mount, UiEventPhase::End)
        ) {
            if self.controller.cancel() {
                self.overlay = DesignerOverlay::default();
                sync_overlay_to_request(surfaces, &self.overlay);
                return Some(Ok(()));
            }
            return None;
        }

        let Some(UiActionPayloadData::Pointer(pointer)) = event.payload() else {
            return None;
        };
        let window_point = [pointer.window_x, pointer.window_y];
        let modifiers = DesignerModifiers {
            shift: event.modifiers().contains(UiActionModifiers::SHIFT),
            alt: event.modifiers().contains(UiActionModifiers::ALT),
        };
        let elements = designer::elements_from_bridge(&surfaces.ui_designer.snapshot.elements);

        match event.what() {
            (UiEventId::Press, UiEventPhase::Start) if pointer.button == UiPointerButton::Primary => {
                match self
                    .controller
                    .press_primary(&elements, &self.selected_id, stage, window_point)
                {
                    DesignerPressAction::Consumed { select_now } => {
                        self.pending_commit = None;
                        if let Some(id) = select_now {
                            self.selected_id = id.clone();
                            let result = session
                                .command(move |session| session.select_asset_structure_row(&id))
                                .unwrap_or_else(|| {
                                    acacia_editor::session::EditorCommandResult::failed(
                                        "Editor session has stopped.",
                                        "ui",
                                        acacia_editor::session::EditorCommandErrorKind::State,
                                        Vec::new(),
                                    )
                                });
                            if !result.is_success() {
                                return Some(Err(result.message));
                            }
                        }
                        Some(Ok(()))
                    }
                    DesignerPressAction::PassThrough => None,
                }
            }
            (UiEventId::Hover, UiEventPhase::Update) => {
                let was_dragging = self.controller.is_dragging();
                let next_overlay =
                    self.controller
                        .move_pointer(&elements, &self.selected_id, stage, window_point, modifiers);
                let overlay_changed = self.overlay != next_overlay;
                self.overlay = next_overlay;
                sync_overlay_to_request(surfaces, &self.overlay);
                (was_dragging || self.controller.is_dragging() || overlay_changed).then_some(Ok(()))
            }
            (UiEventId::Press, UiEventPhase::End) if pointer.button == UiPointerButton::Primary => {
                let committed_rect = self.overlay.live_selection_rect;
                let commit = self.controller.release_primary(stage, window_point, modifiers);
                self.overlay.live_selection_rect = None;
                self.overlay.live_drop_rect = None;
                self.overlay.cursor = "default";
                sync_overlay_to_request(surfaces, &self.overlay);
                match commit {
                    Some(commit) => Some(self.apply_commit(
                        commit,
                        committed_rect,
                        surfaces.ui_designer.snapshot.generation,
                        session,
                    )),
                    None => None,
                }
            }
            _ => None,
        }
    }

    fn sync_preview_surfaces(
        &mut self,
        canvas: acacia_core::Entity,
        visible: bool,
        bounds: [f32; 4],
        scale: f32,
        pan: [f32; 2],
        snapshot: &EditorPanelSnapshot,
        surfaces: &mut EditorSurfaces,
    ) {
        let structure = AssetStructurePanel::from_snapshot(snapshot);
        let asset = selected_asset(snapshot);
        let asset_id = asset.map(|entry| entry.id.clone()).unwrap_or_default();
        let mode = snapshot.presentation.ui_preview_mode;
        let is_ui = asset.is_some_and(is_ui_document_asset);
        let doc_path = asset
            .and_then(|entry| ui_document_source_path(&entry.path))
            .unwrap_or_default();
        let can_design = visible && is_ui && mode == UiDocumentPreviewMode::Document && !doc_path.is_empty();

        if self.selected_asset_id != asset_id || self.preview_mode != Some(mode) || !can_design {
            self.controller.cancel();
            self.overlay = DesignerOverlay::default();
            self.pending_commit = None;
        }
        self.selected_asset_id = asset_id.clone();
        self.preview_mode = Some(mode);
        self.selected_id = if structure.asset_id == asset_id {
            structure.selected_id.clone()
        } else {
            String::new()
        };

        let reference_resolution = if can_design {
            ui_document_canvas_preview_settings(snapshot, &asset_id).reference_resolution
        } else {
            [960.0, 448.0]
        };

        if let Some((_, _, committed_gen)) = &self.pending_commit
            && surfaces.ui_designer.snapshot.generation != *committed_gen
        {
            self.pending_commit = None;
        }

        let request = &mut surfaces.ui_designer.request;
        let next_key = (
            can_design,
            if can_design { doc_path.clone() } else { String::new() },
            reference_resolution,
        );
        if self.last_request_key != next_key {
            self.last_request_key = next_key;
            self.needs_world_sync = true;
        }
        request.active = can_design;
        request.canvas_host = can_design.then_some(canvas);
        request.document_path = if can_design { doc_path } else { String::new() };
        request.reference_resolution = reference_resolution;
        request.viewport_bounds = bounds;
        request.zoom_scale = scale;
        request.pan = pan;
        request.selected_element_id = self.selected_id.clone();
        sync_overlay_to_request(surfaces, &self.overlay);
    }

    fn publish_preview(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        visible: bool,
        bounds: [f32; 4],
        scale: f32,
        pan: [f32; 2],
        snapshot: &EditorPanelSnapshot,
        elements: &Elements,
        bridge: &UiDesignerBridge,
    ) {
        if self.needs_world_sync {
            commands.request_frame_after(std::time::Duration::ZERO);
            self.needs_world_sync = false;
        }
        let can_design = bridge.request.active && visible;
        let reference_resolution = bridge.request.reference_resolution;
        let _ = snapshot;

        let stage = can_design
            .then(|| StageTransform::fit(bounds, reference_resolution, scale, pan))
            .flatten();
        let has_mount_error = bridge.snapshot.mount_error.is_some();
        let ui_designer_visible = can_design && !has_mount_error && stage.is_some();
        self.active = ui_designer_visible && bridge.snapshot.mounted_canvas.is_some();
        self.stage = stage;

        acacia_editor_ui::presentation::text(
            commands,
            document,
            "preview-surface-class",
            if ui_designer_visible { "hidden" } else { "" },
        );
        acacia_editor_ui::presentation::flag(commands, document, "ui-designer-active", ui_designer_visible);

        if ui_designer_visible && let Some(stage) = stage {
            publish_stage_geometry(commands, elements, stage);
            publish_overlays(
                commands,
                document,
                elements,
                stage,
                &bridge.snapshot.elements,
                &self.selected_id,
                &self.overlay,
                self.pending_commit.as_ref(),
                self.controller.is_dragging(),
            );
            set_preview_cursor(commands, elements, self.overlay.cursor);
        } else {
            acacia_editor_ui::presentation::flag(commands, document, "ui-designer-selection-visible", false);
            acacia_editor_ui::presentation::flag(commands, document, "ui-designer-hover-visible", false);
            acacia_editor_ui::presentation::flag(commands, document, "ui-designer-drop-visible", false);
            set_preview_cursor(commands, elements, "default");
        }
    }

    fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        _: u32,
        snapshot: &EditorPanelSnapshot,
        _: &Elements,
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

impl GameUi {
    fn apply_commit(
        &mut self,
        commit: DesignerCommit,
        committed_rect: Option<[f32; 4]>,
        snapshot_generation: u64,
        session: &SessionHandle,
    ) -> Result<(), String> {
        let asset_id = self.selected_asset_id.clone();
        let is_document_mutation = !matches!(commit, DesignerCommit::Select(_));
        let command_result = match commit {
            DesignerCommit::Select(maybe_id) => {
                let next_id = maybe_id.unwrap_or_default();
                if next_id == self.selected_id {
                    return Ok(());
                }
                self.selected_id = next_id.clone();
                session.command(move |session| session.select_asset_structure_row(&next_id))
            }
            DesignerCommit::StyleUpdates {
                element_id,
                properties,
                label,
            } => {
                if asset_id.is_empty() || properties.is_empty() {
                    return Ok(());
                }
                if let Some(rect) = committed_rect {
                    self.pending_commit = Some((element_id.clone(), rect, snapshot_generation));
                }
                session.command(move |session| {
                    let pairs: Vec<(&str, &str)> = properties.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
                    UiEditing::set_ui_document_style_properties(session, &asset_id, &element_id, &pairs, &label)
                })
            }
            DesignerCommit::Reorder {
                element_id,
                target_id,
                position,
            } => {
                if asset_id.is_empty() {
                    return Ok(());
                }
                let drop = match position {
                    DesignerDropPosition::Before => DropPosition::Before,
                    DesignerDropPosition::After => DropPosition::After,
                    DesignerDropPosition::Into => DropPosition::Inside,
                };
                session.command(move |session| {
                    UiEditing::move_ui_element(session, &asset_id, &element_id, &target_id, drop)
                })
            }
        };
        match command_result {
            Some(result) if result.is_success() => {
                session.with_services(|services| services.render().request_asset_preview(3));
                if is_document_mutation {
                    self.needs_world_sync = true;
                }
                Ok(())
            }
            Some(result) => {
                self.pending_commit = None;
                Err(result.message)
            }
            None => {
                self.pending_commit = None;
                Err("Editor session has stopped.".into())
            }
        }
    }
}

fn sync_overlay_to_request(surfaces: &mut EditorSurfaces, overlay: &DesignerOverlay) {
    let request = &mut surfaces.ui_designer.request;
    request.hovered_element_id = overlay.hover_id.clone();
    request.live_selection_rect = overlay.live_selection_rect;
    request.live_drop_rect = overlay.live_drop_rect;
    request.cursor = overlay.cursor;
}

fn publish_stage_geometry(commands: &mut UiPresentationCommands, elements: &Elements, stage: StageTransform) {
    if let Some(canvas_el) = elements.get("ui-designer-canvas") {
        set_px_rect(
            commands,
            canvas_el,
            [stage.origin[0], stage.origin[1], stage.reference[0], stage.reference[1]],
        );
        if let Some(scale_prop) = acacia_ui_style::longhand_id("scale") {
            commands.set(
                canvas_el,
                scale_prop,
                UiPropertyValue::new(UiPropertyValueData::Number(f64::from(stage.scale))),
            );
        }
    }
    if let Some(frame_el) = elements.get("ui-designer-canvas-frame") {
        let rect = stage.stage_rect();
        set_px_rect(
            commands,
            frame_el,
            [rect[0] - 1.0, rect[1] - 1.0, rect[2] + 2.0, rect[3] + 2.0],
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn publish_overlays(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    elements: &Elements,
    stage: StageTransform,
    bridge_elements: &[UiDesignerElementBox],
    selected_id: &str,
    overlay: &DesignerOverlay,
    pending_commit: Option<&(String, [f32; 4], u64)>,
    dragging: bool,
) {
    let designer_elements = designer::elements_from_bridge(bridge_elements);
    let selection_canvas_rect = overlay
        .live_selection_rect
        .or_else(|| {
            pending_commit
                .filter(|(id, _, _)| id == selected_id)
                .map(|(_, rect, _)| *rect)
        })
        .or_else(|| {
            find_element(&designer_elements, selected_id)
                .filter(|el| el.visible)
                .map(|el| el.rect)
        });

    if let (Some(sel_el), Some(rect)) = (elements.get("ui-designer-selection"), selection_canvas_rect) {
        set_px_rect(commands, sel_el, stage.canvas_rect_to_host(rect));
        acacia_editor_ui::presentation::flag(commands, document, "ui-designer-selection-visible", true);
    } else {
        acacia_editor_ui::presentation::flag(commands, document, "ui-designer-selection-visible", false);
    }

    let hover_rect = (!dragging)
        .then_some(overlay.hover_id.as_deref())
        .flatten()
        .filter(|id| *id != selected_id)
        .and_then(|id| find_element(&designer_elements, id))
        .filter(|el| el.visible)
        .map(|el| el.rect);
    if let (Some(hover_el), Some(rect)) = (elements.get("ui-designer-hover"), hover_rect) {
        set_px_rect(commands, hover_el, stage.canvas_rect_to_host(rect));
        acacia_editor_ui::presentation::flag(commands, document, "ui-designer-hover-visible", true);
    } else {
        acacia_editor_ui::presentation::flag(commands, document, "ui-designer-hover-visible", false);
    }

    if let (Some(drop_el), Some(rect)) = (elements.get("ui-designer-drop"), overlay.live_drop_rect) {
        set_px_rect(commands, drop_el, stage.canvas_rect_to_host(rect));
        acacia_editor_ui::presentation::flag(commands, document, "ui-designer-drop-visible", true);
    } else {
        acacia_editor_ui::presentation::flag(commands, document, "ui-designer-drop-visible", false);
    }
}

fn set_px_rect(commands: &mut UiPresentationCommands, element: UiElementId, rect: [f32; 4]) {
    for (property, value) in ["left", "top", "width", "height"].into_iter().zip(rect) {
        if let Some(id) = acacia_ui_style::longhand_id(property) {
            commands.set(
                element,
                id,
                UiPropertyValue::new(UiPropertyValueData::LengthPercentage(UiLengthPercentage::px(value))),
            );
        }
    }
}

fn set_preview_cursor(commands: &mut UiPresentationCommands, elements: &Elements, cursor: &str) {
    if let (Some(preview_el), Some(cursor_prop)) = (
        elements.get("asset-preview-input"),
        acacia_ui_style::longhand_id("cursor"),
    ) {
        commands.set(
            preview_el,
            cursor_prop,
            UiPropertyValue::new(UiPropertyValueData::Keyword(acacia_ui_style::keyword_identity(cursor))),
        );
    }
}

#[cfg(test)]
#[path = "tests/shell.rs"]
mod tests;

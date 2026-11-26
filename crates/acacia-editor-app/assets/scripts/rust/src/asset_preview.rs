use acacia_editor::{
    authoring_source::is_ui_document_asset,
    presentation::{
        asset_structure::AssetStructurePanel,
        assets::selected_asset,
        preview::{UiDocumentPreviewMode, asset_preview_context, css_source_preview},
    },
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{
    UiActionPayloadData, UiDocumentInstanceId, UiEventId, UiEventPhase, UiLengthPercentage,
    UiPointerButton, UiPropertyValue, UiPropertyValueData,
};
use acacia_ui_controls::preview::{Context, Event, Preview};

use crate::{elements::Elements, presentation};

#[derive(Clone, Default)]
pub struct AssetPreview {
    control: Preview,
    bounds: [f32; 4],
    selectable: bool,
    has_image: bool,
    skeleton: bool,
    hovered: Option<u64>,
}

impl AssetPreview {
    pub fn observe(&mut self, snapshot: &UiPresentationSnapshot, elements: &Elements) -> bool {
        let bounds = elements
            .get("asset-preview-input")
            .and_then(|element| snapshot.element(element))
            .filter(|element| element.visible.get())
            .and_then(|element| element.rect.get())
            .map(|rect| [rect.x, rect.y, rect.width.get(), rect.height.get()])
            .unwrap_or_default();
        let changed = self.bounds != bounds;
        self.bounds = bounds;
        if bounds[2] <= 0.0 || bounds[3] <= 0.0 {
            self.cancel();
        }
        changed
    }

    /// Where the preview's input stands in its window: x, y, width, height.
    pub fn bounds(&self) -> [f32; 4] {
        self.bounds
    }

    pub fn cancel(&mut self) {
        self.control.last = None;
        self.control.dragged = false;
        self.hovered = None;
    }

    pub fn input(
        &mut self,
        frames: &acacia_window::WindowInputFrames,
        windows: Option<&acacia_window::Windows>,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        // Slint's preview keeps a drag across a focus change and zooms on the
        // wheel at any time, mid-drag too.
        let window = acacia_window::WindowId(self.hovered?);
        let frame = frames.get(window)?;
        let travel = crate::wheel::travel(frame, windows, window)[1];
        if travel == 0.0 {
            return None;
        }
        // Every line up zooms in a step, the way Slint's preview takes a wheel,
        // whether or not the window it is in has the keyboard.
        let lines = travel / acacia_window::WindowWheelUnit::LINE;
        Some(self.transition(Event::Zoom(1.12f32.powf(lines)), session))
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if event.authored_id() == "asset-preview-input" {
            if event.what() == (UiEventId::Hover, UiEventPhase::Start) {
                self.hovered = Some(event.window());
            } else if event.what() == (UiEventId::Hover, UiEventPhase::End) {
                self.hovered = None;
            }
        }
        #[cfg(feature = "editor-package-acacia-animation3d")]
        if event.what() == (UiEventId::Command, UiEventPhase::End) {
            let mode = match event.authored_id() {
                "preview-skeleton-rest" => Some(acacia_editor::state::SkeletonPreviewMode::Rest),
                "preview-skeleton-bind" => Some(acacia_editor::state::SkeletonPreviewMode::Bind),
                "preview-skeleton-overlay" => {
                    Some(acacia_editor::state::SkeletonPreviewMode::Overlay)
                }
                _ => None,
            };
            if let Some(mode) = mode {
                session.with_session(move |session| {
                    session.presentation_mut().skeleton_preview_mode = mode
                })?;
                session.with_services(|services| services.render().request_asset_preview(3));
                return Some(Ok(()));
            }
        }
        if event.what() == (UiEventId::Command, UiEventPhase::End) {
            let mode = match event.authored_id() {
                "preview-mode-document" => Some(UiDocumentPreviewMode::Document),
                "preview-mode-overlay" => Some(UiDocumentPreviewMode::Overlay),
                "preview-mode-camera2d" => Some(UiDocumentPreviewMode::Camera2D),
                "preview-mode-world2d" => Some(UiDocumentPreviewMode::World2D),
                _ => None,
            };
            if let Some(mode) = mode {
                session.with_session(move |session| {
                    session.presentation_mut().ui_preview_mode = mode
                })?;
                session.with_services(|services| services.render().request_asset_preview(3));
                return Some(Ok(()));
            }
        }
        let transition = if event.what() == (UiEventId::Command, UiEventPhase::End) {
            match event.authored_id() {
                "preview-zoom-in" => Event::Zoom(1.12),
                "preview-zoom-out" => Event::Zoom(1.0 / 1.12),
                "preview-reset" => Event::Reset,
                _ => return None,
            }
        } else if event.authored_id() == "asset-preview-input" {
            match (event.what(), event.payload()) {
                (
                    (UiEventId::Press, UiEventPhase::Cancel)
                    | (UiEventId::Focus, UiEventPhase::End)
                    | (UiEventId::Mount, UiEventPhase::End),
                    _,
                ) => Event::Cancel,
                (kind, Some(UiActionPayloadData::Pointer(pointer))) => {
                    let point = [
                        pointer.window_x - self.bounds[0],
                        pointer.window_y - self.bounds[1],
                    ];
                    match kind {
                        (UiEventId::Press, UiEventPhase::Start)
                            if pointer.button == UiPointerButton::Primary =>
                        {
                            Event::Press(point)
                        }
                        (UiEventId::Press, UiEventPhase::End)
                            if pointer.button == UiPointerButton::Primary =>
                        {
                            Event::Release(point)
                        }
                        (UiEventId::Hover, UiEventPhase::Update) => Event::Move(point),
                        _ => return None,
                    }
                }
                _ => return None,
            }
        } else {
            return None;
        };
        Some(self.transition(transition, session))
    }

    fn transition(&mut self, transition: Event, session: &SessionHandle) -> Result<(), String> {
        if !self.has_image {
            return Ok(());
        }
        #[cfg(all(
            feature = "editor-package-acacia-animation3d",
            feature = "editor-package-acacia-rendering3d"
        ))]
        if self.skeleton
            && let Event::Move(point) = &transition
        {
            if let Some(last) = self.control.last {
                let dx = point[0] - last[0];
                let dy = point[1] - last[1];
                self.control.last = Some(*point);
                self.control.dragged |= dx != 0.0 || dy != 0.0;
                session
                    .with_services(move |services| services.render().orbit_asset_preview(dx, dy));
            }
            return Ok(());
        }
        let image = session
            .with_services(|services| services.render().asset_preview_size())
            .unwrap_or_default();
        let identity = self.control.identity.clone();
        let pick = self.control.transition(
            transition,
            &Context {
                identity: &identity,
                viewport: [self.bounds[2], self.bounds[3]],
                image: [image.0 as f32, image.1 as f32],
                selectable: self.selectable,
            },
        );
        if let Some(point) = pick
            && let Some(id) = session
                .with_services(move |services| services.render().pick_asset_preview_element(point))
                .flatten()
        {
            return session
                .command(move |session| session.select_asset_structure_row(&id))
                .map(crate::actions::result)
                .unwrap_or_else(|| Err("Editor session has stopped.".into()));
        }
        Ok(())
    }

    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
        elements: &Elements,
    ) {
        let structure = AssetStructurePanel::from_snapshot(snapshot);
        let (label, detail, message, has_preview) = asset_preview_context(snapshot, &structure);
        let asset = selected_asset(snapshot);
        let source = asset.and_then(|asset| css_source_preview(snapshot, asset));
        self.selectable = asset.is_some_and(is_ui_document_asset);
        self.skeleton = snapshot.skeleton_inspection.is_some();
        #[cfg(feature = "editor-package-acacia-animation3d")]
        {
            use acacia_animation3d_editor::montage_authoring::MontageEditorSnapshot;
            use acacia_animation3d_editor::motion_database_authoring::MotionDatabaseEditorSnapshot;
            use acacia_animation3d_editor::retarget_authoring::RetargetEditorSnapshot;
            self.skeleton |= snapshot
                .extensions
                .get::<RetargetEditorSnapshot>()
                .is_some_and(|view| view.asset_id.to_string() == snapshot.selected_asset_id);
            self.skeleton |=
                acacia_animation3d_editor::presentation::clip_preview::selected_clip_preview(
                    snapshot,
                )
                .is_some();
            self.skeleton |= snapshot
                .extensions
                .get::<MontageEditorSnapshot>()
                .is_some_and(|view| view.asset_id.to_string() == snapshot.selected_asset_id);
            self.skeleton |= snapshot
                .extensions
                .get::<MotionDatabaseEditorSnapshot>()
                .is_some_and(|view| view.asset_id.to_string() == snapshot.selected_asset_id);
        }
        #[cfg(all(
            feature = "editor-package-acacia-animation3d",
            feature = "editor-package-acacia-graph"
        ))]
        {
            use acacia_animation3d_editor::ik_authoring::IkPanelView;
            self.skeleton |= snapshot
                .extensions
                .get::<IkPanelView>()
                .is_some_and(|view| view.asset_id.to_string() == snapshot.selected_asset_id);
        }
        self.has_image = has_preview && source.is_none();
        let identity = asset.map(|asset| asset.id.as_str()).unwrap_or_default();
        self.control.transition(
            Event::Sync,
            &Context {
                identity,
                viewport: [self.bounds[2], self.bounds[3]],
                image: [0.0; 2],
                selectable: self.selectable,
            },
        );
        for (key, value) in [
            // Slint's header names the asset only while it has a preview.
            (
                "preview-label",
                if has_preview { label.as_str() } else { "" },
            ),
            ("preview-detail", detail.as_str()),
            ("preview-message", message.as_str()),
            (
                "preview-empty-message",
                if detail.is_empty() {
                    "Select a structured asset to preview."
                } else {
                    detail.as_str()
                },
            ),
            ("preview-source", source.as_deref().unwrap_or_default()),
        ] {
            presentation::text(commands, document, key, value);
        }
        for mode in [
            UiDocumentPreviewMode::Document,
            UiDocumentPreviewMode::Overlay,
            UiDocumentPreviewMode::Camera2D,
            UiDocumentPreviewMode::World2D,
        ] {
            presentation::text(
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
        for (key, value) in [
            ("preview-ui", self.selectable),
            ("preview-skeleton", snapshot.skeleton_inspection.is_some()),
            ("preview-info", !detail.is_empty() || !message.is_empty()),
            ("preview-image", self.has_image),
            ("preview-source-visible", source.is_some()),
            ("preview-empty", !has_preview),
            // Zoom In stays enabled, as in Slint; the control caps the scale.
            ("preview-zoom-out", self.control.scale > 1.0),
        ] {
            presentation::flag(commands, document, key, value);
        }
        presentation::text(
            commands,
            document,
            "preview-scale",
            &format!("{}%", (self.control.scale * 100.0).round() as u32),
        );
        let size = [
            self.bounds[2] * self.control.scale,
            self.bounds[3] * self.control.scale,
        ];
        let rect = [
            (self.bounds[2] - size[0]) / 2.0 + self.control.pan[0],
            (self.bounds[3] - size[1]) / 2.0 + self.control.pan[1],
            size[0],
            size[1],
        ];
        for name in ["asset-preview-surface", "asset-preview-overlay"] {
            if let Some(element) = elements.get(name) {
                for (property, value) in ["left", "top", "width", "height"].into_iter().zip(rect) {
                    commands.set(
                        element,
                        acacia_ui::longhand_id(property).unwrap(),
                        UiPropertyValue::new(UiPropertyValueData::LengthPercentage(
                            UiLengthPercentage::px(value),
                        )),
                    );
                }
            }
        }
    }
}

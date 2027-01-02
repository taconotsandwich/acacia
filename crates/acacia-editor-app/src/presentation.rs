use acacia_core::engine::EntityBits;
use std::{any::Any, collections::BTreeMap, rc::Rc};

use acacia_core::Entity;
use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_ecs::{Phase, World};
use acacia_editor_host::{
    presentation::{
        EditorDomForward, EditorDomForwarder, EditorDomOp, EditorDomProxy, EditorDrawItem, EditorElementImage,
        EditorTextUnit, PresentationEndpoint, PresentationPayload, PresentationProvider, PresentationUIEvent,
        apply_editor_dom_ops,
    },
    session_thread::{
        EditorOverlayCanvases, EditorSettingsPageCanvas, EditorWindowCanvases, OverlayCanvasMap, SessionHandle,
    },
};
use acacia_scripting_core::StatusCode;
use acacia_ui::plugin::UI_POST_CURSOR_SET;
use acacia_ui_api::{
    DomRect, UIBindingId, UIBindingWrite, UICollectionChange, UICollectionId, UICollectionKey, UICollectionRecord,
    UICommandError, UIDocumentInstanceId, UIScrollAlignment, UITextRange, UIValue,
};
use acacia_ui_ffi::{UIDomFallback, bind_dom_fallback, ui_error_status};
use acacia_ui_mount::{UIDocumentStore, UIDrawItem, UIImage, UIImageParts, ui_image_parts};

/// The wire form of `image`.
fn editor_image(image: UIImage) -> EditorElementImage {
    match ui_image_parts(image) {
        UIImageParts::Sprite(id) => EditorElementImage::Sprite { id },
        UIImageParts::Texture(texture) => match texture_ref_parts(texture) {
            TextureRefParts::Nil => EditorElementImage::Nil,
            TextureRefParts::Texture(id) => EditorElementImage::Asset { id },
            TextureRefParts::RenderTexture(id) => EditorElementImage::RenderAsset { id },
            TextureRefParts::RuntimeTexture(handle) => EditorElementImage::Runtime { handle },
            TextureRefParts::RuntimeRenderTexture(handle) => EditorElementImage::Render { handle },
        },
    }
}

fn entity_bits(entity: Entity) -> u64 {
    if entity == Entity::PLACEHOLDER {
        0
    } else {
        ((entity.generation() as u64) << 32) | (entity.index() as u64)
    }
}

#[derive(Default)]
struct EditorPresentation(EditorDomProxy);

struct ProxyFallback(EditorDomProxy);

impl ProxyFallback {
    /// Queue `op` for the main thread, which counts as a change.
    fn record(&self, op: EditorDomOp) -> Result<bool, StatusCode> {
        self.0.record(op).map(|()| true).map_err(ui_error_status)
    }
}

impl UIDomFallback for ProxyFallback {
    fn is_mounted(&self, canvas: Entity) -> bool {
        self.0.is_mounted(canvas)
    }

    fn document_instance(&self, canvas: Entity) -> Option<UIDocumentInstanceId> {
        self.0.document_instance(canvas)
    }

    fn root(&self, canvas: Entity) -> Option<Entity> {
        self.0.root(canvas)
    }

    fn get_element(&self, canvas: Entity, element: Entity) -> bool {
        self.0.get_element(canvas, element)
    }

    fn get_element_by_id(&self, canvas: Entity, id: &str) -> Option<Entity> {
        self.0.get_element_by_id(canvas, id)
    }

    fn get_bounding_client_rect(&self, canvas: Entity, element: Entity) -> Result<DomRect, StatusCode> {
        self.0
            .get_bounding_client_rect(canvas, element)
            .map_err(ui_error_status)
    }

    fn scroll_offset(&self, canvas: Entity, element: Entity) -> Result<[f32; 2], StatusCode> {
        self.0.scroll_offset(canvas, element).map_err(ui_error_status)
    }

    fn clear_focus(&self, canvas: Entity) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::ClearFocus {
            canvas: entity_bits(canvas),
        })
    }

    fn set_text_content(&self, canvas: Entity, element: Entity, text: &str) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetTextContent {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            text: text.to_owned(),
        })
    }

    fn set_attribute(&self, canvas: Entity, element: Entity, name: &str, value: &str) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetAttribute {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            name: name.to_owned(),
            value: value.to_owned(),
        })
    }

    fn remove_attribute(&self, canvas: Entity, element: Entity, name: &str) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::RemoveAttribute {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            name: name.to_owned(),
        })
    }

    fn class_set(&self, canvas: Entity, element: Entity, token: &str, enabled: bool) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetClass {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            token: token.to_owned(),
            enabled,
        })
    }

    fn class_replace(
        &self,
        canvas: Entity,
        element: Entity,
        old_token: &str,
        new_token: &str,
    ) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::ReplaceClass {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            old_token: old_token.to_owned(),
            new_token: new_token.to_owned(),
        })
    }

    fn style_set_property(
        &self,
        canvas: Entity,
        element: Entity,
        property: &str,
        value: &str,
    ) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetStyleProperty {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            property: property.to_owned(),
            value: value.to_owned(),
        })
    }

    fn style_remove_property(&self, canvas: Entity, element: Entity, property: &str) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::RemoveStyleProperty {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            property: property.to_owned(),
        })
    }

    fn set_hidden(&self, canvas: Entity, element: Entity, value: bool) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetHidden {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            value,
        })
    }

    fn set_enabled(&self, canvas: Entity, element: Entity, value: bool) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetEnabled {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            value,
        })
    }

    fn set_value(&self, canvas: Entity, element: Entity, value: &str) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetValue {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            value: value.to_owned(),
        })
    }

    fn set_value_as_number(&self, canvas: Entity, element: Entity, value: Option<f64>) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetValueAsNumber {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            value,
        })
    }

    fn set_checked(&self, canvas: Entity, element: Entity, value: bool) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetChecked {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            value,
        })
    }

    fn set_read_only(&self, canvas: Entity, element: Entity, value: bool) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetReadOnly {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            value,
        })
    }

    fn set_input_mode(&self, canvas: Entity, element: Entity, value: &str) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetInputMode {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            value: value.to_owned(),
        })
    }

    fn set_expanded(&self, canvas: Entity, element: Entity, value: bool) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetExpanded {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            value,
        })
    }

    fn set_selected_index(&self, canvas: Entity, element: Entity, index: Option<i64>) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetSelectedIndex {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            index,
        })
    }

    fn set_selected_key(
        &self,
        canvas: Entity,
        element: Entity,
        key: Option<UICollectionKey>,
    ) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetSelectedKey {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            key,
        })
    }

    fn set_selected_keys(
        &self,
        canvas: Entity,
        element: Entity,
        keys: Vec<UICollectionKey>,
    ) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetSelectedKeys {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            keys,
        })
    }

    fn set_text_selection(&self, canvas: Entity, element: Entity, anchor: u32, focus: u32) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetTextSelection {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            anchor,
            focus,
            unit: EditorTextUnit::Utf16,
        })
    }

    fn replace_selection(&self, canvas: Entity, element: Entity, text: &str) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::ReplaceSelection {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            text: text.to_owned(),
        })
    }

    fn set_text_ranges(&self, canvas: Entity, element: Entity, ranges: Vec<UITextRange>) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetTextRanges {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            ranges,
            unit: EditorTextUnit::Utf16,
        })
    }

    fn set_tree_expanded(
        &self,
        canvas: Entity,
        element: Entity,
        key: UICollectionKey,
        expanded: bool,
    ) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetTreeExpanded {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            key,
            expanded,
        })
    }

    fn set_state(&self, canvas: Entity, element: Entity, name: &str, enabled: bool) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetState {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            name: name.to_owned(),
            enabled,
        })
    }

    fn set_scroll_offset(&self, canvas: Entity, element: Entity, offset: [f32; 2]) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetScrollOffset {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            offset,
        })
    }

    fn focus(&self, canvas: Entity, element: Entity) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::Focus {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
        })
    }

    fn blur(&self, canvas: Entity, element: Entity) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::Blur {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
        })
    }

    fn show_modal(&self, canvas: Entity, element: Entity) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::ShowModal {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
        })
    }

    fn close(&self, canvas: Entity, element: Entity) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::Close {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
        })
    }

    fn show_popover(&self, canvas: Entity, element: Entity) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::ShowPopover {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
        })
    }

    fn toggle_popover(&self, canvas: Entity, element: Entity, force: Option<bool>) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::TogglePopover {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            force,
        })
    }

    fn scroll_into_view(
        &self,
        canvas: Entity,
        element: Entity,
        block: UIScrollAlignment,
        inline: UIScrollAlignment,
    ) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::ScrollIntoView {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            block,
            inline,
        })
    }

    fn set_binding(&self, canvas: Entity, binding: UIBindingId, value: UIValue) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::SetBinding {
            canvas: entity_bits(canvas),
            binding,
            value,
        })
    }

    fn apply_bindings(&self, canvas: Entity, writes: Vec<UIBindingWrite>) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::ApplyBindings {
            canvas: entity_bits(canvas),
            writes,
        })
    }

    fn replace_collection(
        &self,
        canvas: Entity,
        collection: UICollectionId,
        records: Vec<UICollectionRecord>,
    ) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::ReplaceCollection {
            canvas: entity_bits(canvas),
            collection,
            records,
        })
    }

    fn apply_collection_diff(
        &self,
        canvas: Entity,
        collection: UICollectionId,
        changes: Vec<UICollectionChange>,
    ) -> Result<bool, StatusCode> {
        self.record(EditorDomOp::ApplyCollectionDiff {
            canvas: entity_bits(canvas),
            collection,
            changes,
        })
    }

    fn replace_draw_list(&self, canvas: Entity, element: Entity, items: Vec<UIDrawItem>) -> Result<bool, StatusCode> {
        let converted = items
            .into_iter()
            .map(|item| EditorDrawItem {
                kind: item.kind,
                fill_rule: item.fill_rule,
                bounds: item.bounds.to_array(),
                fill: [item.fill.r(), item.fill.g(), item.fill.b(), item.fill.a()],
                stroke: [item.stroke.r(), item.stroke.g(), item.stroke.b(), item.stroke.a()],
                stroke_width: item.stroke_width,
                font_size: item.font_size,
                data: item.data,
            })
            .collect();
        self.record(EditorDomOp::ReplaceDrawList {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            items: converted,
        })
    }

    fn set_image(&self, canvas: Entity, element: Entity, image: UIImage) -> Result<(), StatusCode> {
        self.record(EditorDomOp::SetImage {
            canvas: entity_bits(canvas),
            element: entity_bits(element),
            image: editor_image(image),
        })
        .map(drop)
    }
}

const PRESENTATION: PresentationProvider = PresentationProvider {
    create: || Rc::new(EditorPresentation::default()),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(PRESENTATION);
}

impl PresentationEndpoint for EditorPresentation {
    fn bind(&self) -> Box<dyn Any> {
        Box::new(bind_dom_fallback(Rc::new(ProxyFallback(self.0.clone()))))
    }

    fn receive(&self, payload: PresentationPayload) {
        self.0.receive(
            *payload
                .downcast::<EditorDomForward>()
                .expect("the editor frontend sends UI presentation deliveries"),
        );
    }

    fn take(&self) -> Vec<EditorDomOp> {
        self.0.take_recorded()
    }

    fn presents(&self, canvas: Entity) -> bool {
        self.0.presents(canvas)
    }

    fn document_instance(&self, canvas: Entity) -> Option<UIDocumentInstanceId> {
        self.0.document_instance(canvas)
    }

    fn root(&self, canvas: Entity) -> Option<Entity> {
        self.0.root(canvas)
    }

    fn get_element(&self, canvas: Entity, element: Entity) -> bool {
        self.0.get_element(canvas, element)
    }

    fn get_element_by_id(&self, canvas: Entity, id: &str) -> Option<Entity> {
        self.0.get_element_by_id(canvas, id)
    }

    fn record_op(&self, op: EditorDomOp) -> Result<(), UICommandError> {
        self.0.record(op)
    }

    fn take_events(&self, canvas: Entity) -> Vec<PresentationUIEvent> {
        self.0
            .take_event_wire(canvas)
            .into_iter()
            .map(|event| PresentationUIEvent {
                frame: event.frame,
                sequence: event.sequence,
                wire: event.wire,
            })
            .collect()
    }
}

const FORWARD_PLACEMENTS_SET: &str = "editor_forward_placements";

pub(crate) fn install(app: &mut acacia_app::App) {
    app.add_resource(EditorDomForwarder::default());
    app.add_exclusive_system(Phase::Update, forward_presentation);
    app.add_exclusive_system_to_set(Phase::LateUpdate, FORWARD_PLACEMENTS_SET, forward_placements);
    app.schedule
        .configure_set_order(Phase::LateUpdate, UI_POST_CURSOR_SET, FORWARD_PLACEMENTS_SET);
}

/// Tell the session where this frame left the elements it presents to.
///
/// Editor code runs in `Update`, before layout, so what a frame moved is
/// passed on once its layout and semantics settled: the next frame's code
/// reads it, whether or not that frame moves anything itself.
pub(crate) fn forward_placements(world: &mut World) {
    let Some(forward) = world
        .resources()
        .borrow_mut::<EditorDomForwarder>()
        .and_then(|mut forwarder| forwarder.forward_canvases(world))
    else {
        return;
    };
    let Some(session) = world.get_resource::<SessionHandle>().as_deref().cloned() else {
        return;
    };
    if forward.mounts_changed() {
        let MountedCanvases {
            windows,
            overlays,
            settings_page,
        } = MountedCanvases::of(world);
        session.present_mounts(Box::new(forward), windows, overlays, settings_page);
        return;
    }
    session.pass_on_presentation(Box::new(forward));
}

/// The canvases editor code presents on, each with a document mounted on it.
///
/// The shell makes a canvas in `EarlyUpdate` and its document mounts in
/// `LateUpdate`; `forward_placements` presents mount changes once layout
/// settles so editor code never sees an unmounted canvas.
#[derive(Default)]
struct MountedCanvases {
    windows: BTreeMap<String, Entity>,
    overlays: OverlayCanvasMap,
    settings_page: Option<(u64, Entity)>,
}

impl MountedCanvases {
    fn of(world: &World) -> Self {
        let Some(store) = world.get_resource::<UIDocumentStore>() else {
            return Self::default();
        };
        let mounted = |canvases: &BTreeMap<String, Entity>| -> BTreeMap<String, Entity> {
            canvases
                .iter()
                .filter(|(_, canvas)| store.get(**canvas).is_some())
                .map(|(id, canvas)| (id.clone(), *canvas))
                .collect()
        };
        Self {
            windows: world
                .get_resource::<EditorWindowCanvases>()
                .map(|canvases| mounted(&canvases.0))
                .unwrap_or_default(),
            overlays: world
                .get_resource::<EditorOverlayCanvases>()
                .map(|canvases| {
                    canvases
                        .0
                        .iter()
                        .map(|(viewport, overlays)| (viewport.clone(), mounted(overlays)))
                        .filter(|(_, overlays)| !overlays.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
            settings_page: world
                .get_resource::<EditorSettingsPageCanvas>()
                .and_then(|page| page.0)
                .filter(|(_, canvas)| store.get(*canvas).is_some()),
        }
    }
}

pub fn forward_presentation(world: &mut World) {
    let forward = {
        let world = &*world;
        match world.resources().borrow_mut::<EditorDomForwarder>() {
            Some(mut forwarder) => forwarder.forward(world),
            None => return,
        }
    };
    let MountedCanvases {
        windows: canvases,
        overlays,
        settings_page,
    } = MountedCanvases::of(world);
    if forward.is_none() && canvases.is_empty() && overlays.is_empty() && settings_page.is_none() {
        return;
    }
    let Some(session) = world.get_resource::<SessionHandle>().as_deref().cloned() else {
        return;
    };
    let mounts_changed = forward.as_ref().is_some_and(EditorDomForward::mounts_changed);
    let raises_nothing = canvases.is_empty()
        && overlays.is_empty()
        && settings_page.is_none()
        && forward.as_ref().is_none_or(|forward| forward.events().is_empty());
    match forward {
        Some(forward) if raises_nothing && mounts_changed => {
            session.present_mounts(Box::new(forward), canvases, overlays, settings_page);
        }
        Some(forward) if raises_nothing => session.pass_on_presentation(Box::new(forward)),
        forward => {
            if let Some(ops) = session.present(
                forward.map(|forward| Box::new(forward) as PresentationPayload),
                canvases,
                overlays,
                settings_page,
            ) {
                apply_editor_dom_ops(world, &ops);
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/session_presentation.rs"]
pub(crate) mod tests;

//! Editor-owned offscreen HTML surface used by Graph authoring.
//!
//! This mounts a normal `UICanvas` with a loaded `UIDocument` handle into the
//! existing headless renderer. It is presentation-only: input mutates only the
//! mounted DOM and no API here can write HTML or Graph source.

use acacia_core::AssetId;
use acacia_loader::Handle;

use super::ViewportRenderer;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiDocumentInteraction {
    pub target_role: Option<String>,
    pub target_id: Option<String>,
    pub node_id: Option<String>,
    pub property: Option<String>,
    /// 0-based sub-field index when the committed control is one component of a
    /// multi-component property (vector/color/rect), or `None` for whole-value
    /// controls. Read off the same `data-graph-property` node so the property and
    /// its component always travel together.
    pub component: Option<usize>,
    pub value: Option<String>,
    /// True when the clicked control is a projected enum field (a `<button>` tagged
    /// `data-graph-enum`). The shell opens the enum dropdown for it instead of
    /// committing; `field_rect` carries where to anchor that popover.
    pub enum_field: bool,
    /// Absolute layout rect `[x, y, width, height]` of the enum field in the mounted
    /// surface's pixel space (the same space the raster is drawn in), so the shell
    /// can anchor the dropdown to the field. `None` unless `enum_field` is set.
    pub field_rect: Option<[f32; 4]>,
    pub clicked: bool,
    pub text_focused: bool,
}

impl ViewportRenderer {
    /// Replace the renderer's loaded world with one ordinary screen-space HTML
    /// canvas. `node_id` is retained for stable hit/event routing.
    pub fn reload_ui_document_surface(
        &mut self,
        node_id: AssetId,
        document: acacia_ui::UIDocument,
        surface_size: [u32; 2],
    ) {
        for entity in std::mem::take(&mut self.world_entities) {
            self.app.world.despawn(entity);
        }
        self.entity_to_node.clear();
        self.set_ui_selection_highlight(None);

        let document_id = AssetId::from_stable_name("acacia://editor/graph/html-surface");
        let handle = Handle::<acacia_ui::UIDocument>::new(document_id);
        handle.set_loading();
        handle.set_loaded(document);

        let entity = self.app.world.spawn();
        self.app.world.add_component(
            entity,
            acacia_ui::UICanvas {
                document: handle,
                mode: acacia_ui::RenderMode::ScreenSpaceOverlay,
                scale_mode: acacia_ui::CanvasScaleMode::ConstantPixelSize,
                target_window: acacia_window::PRIMARY_WINDOW_ID,
                sort_order: 0,
                target_camera: None,
                world_placement: None,
                reference_resolution: [surface_size[0] as f32, surface_size[1] as f32],
                screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
            },
        );
        self.entity_to_node.insert(entity, node_id.to_string());
        self.world_entities.push(entity);
        self.resize(surface_size[0], surface_size[1]);
    }

    /// Dispatch explicit pointer/text facts into the single mounted offscreen
    /// canvas and return semantic metadata from its transient DOM state. The
    /// caller may turn that metadata into an editor command; this method itself
    /// has no source-writing capability.
    pub fn dispatch_ui_document_surface_input(
        &mut self,
        frame: acacia_ui::UiCanvasInputFrame,
    ) -> UiDocumentInteraction {
        let time_secs = self
            .app
            .world
            .get_resource::<acacia_app::Time>()
            .map_or(0.0, |time| time.total_secs());
        let Some(mut store) = self
            .app
            .world
            .remove_resource::<acacia_ui::UiDocumentStore>()
        else {
            return UiDocumentInteraction::default();
        };
        let mut events = self
            .app
            .world
            .remove_resource::<acacia_ui::UiEventQueue>()
            .unwrap_or_default();
        events.events.clear();

        let interaction = if let Some((&entity, state)) = store.iter_mut().next() {
            acacia_ui::dispatch_ui_canvas_input(entity, state, &frame, &mut events, time_secs);
            let click = events
                .events
                .iter()
                .rev()
                .find(|event| event.event_type == acacia_ui::UiEventType::Click);
            let target = click
                .map(|event| event.dom_index)
                .or(state.hovered_node)
                .or(state.focused_node);
            target.map_or_else(
                || UiDocumentInteraction {
                    text_focused: state.focused_node.is_some(),
                    ..UiDocumentInteraction::default()
                },
                |target| interaction_for_dom_node(state, target, click.is_some()),
            )
        } else {
            UiDocumentInteraction::default()
        };

        self.app.world.insert_resource(store);
        self.app.world.insert_resource(events);
        interaction
    }
}

fn interaction_for_dom_node(
    state: &acacia_ui::UICanvasState,
    target: u32,
    clicked: bool,
) -> UiDocumentInteraction {
    let mut interaction = UiDocumentInteraction {
        clicked,
        text_focused: state.focused_node.is_some(),
        ..UiDocumentInteraction::default()
    };
    let mut current = Some(target);
    while let Some(index) = current {
        let Some(node) = state.dom.nodes.get(index as usize) else {
            break;
        };
        if interaction.property.is_none() {
            if let Some(property) = node.attribute("data-graph-property") {
                interaction.property = Some(property.to_string());
                interaction.value = control_value(node);
                interaction.component = node
                    .attribute("data-graph-component")
                    .and_then(|value| value.parse::<usize>().ok());
                if node.attribute("data-graph-enum").is_some() {
                    interaction.enum_field = true;
                    interaction.field_rect = absolute_dom_rect(state, index);
                }
            }
        }
        if node.attribute("data-graph-role") == Some("node") && interaction.node_id.is_none() {
            interaction.node_id = node.attribute("data-acacia-id").map(str::to_string);
        }
        if interaction.target_role.is_none() {
            if let Some(role @ ("node" | "port" | "edge" | "group" | "note" | "variable")) =
                node.attribute("data-graph-role")
            {
                if let Some(id) = node.attribute("data-acacia-id") {
                    interaction.target_role = Some(role.to_string());
                    interaction.target_id = Some(id.to_string());
                }
            }
        }
        current = node.parent;
    }
    interaction
}

/// Absolute layout rect `[x, y, width, height]` of a DOM node in the mounted
/// surface's pixel space, accumulated from taffy origins along the parent chain
/// (the same walk the preview hit-test uses). This equals the surface-space rect
/// the raster is drawn in, so an overlay can be anchored to a projected field.
/// Nodes without a computed layout contribute nothing; `None` only if the index
/// itself is out of range.
fn absolute_dom_rect(state: &acacia_ui::UICanvasState, index: u32) -> Option<[f32; 4]> {
    let mut path = Vec::new();
    let mut cursor = Some(index);
    while let Some(idx) = cursor {
        path.push(idx);
        cursor = state.dom.nodes.get(idx as usize)?.parent;
    }
    let (mut x, mut y, mut w, mut h) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for &idx in path.iter().rev() {
        if let Some(taffy_id) = state.dom.nodes[idx as usize].taffy_node {
            let layout = state.layout_tree.layout(taffy_id);
            x += layout.x;
            y += layout.y;
            w = layout.width;
            h = layout.height;
        }
    }
    Some([x, y, w, h])
}

fn control_value(node: &acacia_ui::DomNode) -> Option<String> {
    match node.tag.as_str() {
        "toggle" => Some(
            (node.attribute("checked") == Some("true"))
                .then_some("true")
                .unwrap_or("false")
                .to_string(),
        ),
        "slider" => node.attribute("value").map(str::to_string),
        "input" => node
            .text_content
            .clone()
            .or_else(|| node.attribute("value").map(str::to_string)),
        _ => node.attribute("value").map(str::to_string),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_html_surface_mounts_as_one_runtime_canvas() {
        let mut renderer = ViewportRenderer::new(64, 64);
        let id = AssetId::from_stable_name("test://graph/html-surface");
        renderer.reload_ui_document_surface(
            id,
            acacia_ui::parse_ui_document(
                r#"<html><body><button data-acacia-id="node">Node</button></body></html>"#,
            ),
            [320, 180],
        );

        assert_eq!(renderer.world_entity_count(), 1);
        assert_eq!((renderer.width(), renderer.height()), (320, 180));
        assert_eq!(
            renderer.entity_to_node.values().next(),
            Some(&id.to_string())
        );
    }
}

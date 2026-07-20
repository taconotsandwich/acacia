use acacia_ui_layout::DirtyFlags;

use crate::{DomTree, UICanvasState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum UiPresentationStyleProperty {
    Display = 0,
    Opacity = 1,
    PointerEvents = 2,
    Left = 3,
    Top = 4,
    Width = 5,
    Height = 6,
    MinHeight = 7,
    BackgroundColor = 8,
    Position = 9,
    MarginLeft = 10,
    MarginTop = 11,
    BackgroundImage = 12,
    Color = 13,
    ZIndex = 14,
}

impl UiPresentationStyleProperty {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Display),
            1 => Some(Self::Opacity),
            2 => Some(Self::PointerEvents),
            3 => Some(Self::Left),
            4 => Some(Self::Top),
            5 => Some(Self::Width),
            6 => Some(Self::Height),
            7 => Some(Self::MinHeight),
            8 => Some(Self::BackgroundColor),
            9 => Some(Self::Position),
            10 => Some(Self::MarginLeft),
            11 => Some(Self::MarginTop),
            12 => Some(Self::BackgroundImage),
            13 => Some(Self::Color),
            14 => Some(Self::ZIndex),
            _ => None,
        }
    }

    fn css_name(self) -> &'static str {
        match self {
            Self::Display => "display",
            Self::Opacity => "opacity",
            Self::PointerEvents => "pointer-events",
            Self::Left => "left",
            Self::Top => "top",
            Self::Width => "width",
            Self::Height => "height",
            Self::MinHeight => "min-height",
            Self::BackgroundColor => "background-color",
            Self::Position => "position",
            Self::MarginLeft => "margin-left",
            Self::MarginTop => "margin-top",
            Self::BackgroundImage => "background-image",
            Self::Color => "color",
            Self::ZIndex => "z-index",
        }
    }
}

pub fn set_presentation_text(
    state: &mut UICanvasState,
    authored_id: &str,
    value: &str,
) -> Option<bool> {
    let index = find_authored_node(&state.dom, authored_id)?;
    let changed = state.dom.nodes[index as usize].text_content.as_deref() != Some(value);
    if changed {
        state.dom.nodes[index as usize].text_content = Some(value.to_owned());
        state
            .dom
            .mark_dirty(index, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
    }
    Some(changed)
}

pub fn set_presentation_style(
    state: &mut UICanvasState,
    authored_id: &str,
    property: UiPresentationStyleProperty,
    value: &str,
) -> Option<bool> {
    let index = find_authored_node(&state.dom, authored_id)?;
    let attribute = format!("style:{}", property.css_name());
    let node = &mut state.dom.nodes[index as usize];
    let existing = node
        .attributes
        .iter()
        .position(|(name, _)| name == &attribute);
    let changed = match (existing, value.is_empty()) {
        (None, true) => false,
        (Some(slot), true) => {
            node.attributes.remove(slot);
            true
        }
        (Some(slot), false) if node.attributes[slot].1 == value => false,
        (Some(slot), false) => {
            node.attributes[slot].1 = value.to_owned();
            true
        }
        (None, false) => {
            node.attributes.push((attribute, value.to_owned()));
            true
        }
    };
    if changed {
        state.dom.mark_dirty(
            index,
            DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
        );
    }
    Some(changed)
}

pub fn set_presentation_class(
    state: &mut UICanvasState,
    authored_id: &str,
    class_name: &str,
    enabled: bool,
) -> Option<bool> {
    let index = find_authored_node(&state.dom, authored_id)?;
    let node = &mut state.dom.nodes[index as usize];
    let existing = node.classes.iter().position(|class| class == class_name);
    let changed = match (existing, enabled) {
        (None, true) => {
            node.classes.push(class_name.to_owned());
            true
        }
        (Some(slot), false) => {
            node.classes.remove(slot);
            true
        }
        _ => false,
    };
    if changed {
        state.dom.mark_dirty(
            index,
            DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
        );
    }
    Some(changed)
}

pub fn ui_action_id(value: &str) -> u64 {
    if value.is_empty() {
        return 0;
    }

    let mut hash = 0xcbf29ce484222325_u64;
    for byte in value.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    if hash == 0 {
        1
    } else {
        hash
    }
}

pub fn action_id_for_node(dom: &DomTree, node_index: u32) -> Option<u64> {
    let mut current = Some(node_index);
    while let Some(index) = current {
        let node = dom.nodes.get(index as usize)?;
        if let Some(action) = node.attribute("data-action") {
            let id = ui_action_id(action);
            if id != 0 {
                return Some(id);
            }
        }
        current = node.parent;
    }
    None
}

fn find_authored_node(dom: &DomTree, authored_id: &str) -> Option<u32> {
    dom.nodes
        .iter()
        .position(|node| {
            node.attribute("data-acacia-id") == Some(authored_id)
                || node.id.as_deref() == Some(authored_id)
        })
        .map(|index| index as u32)
}

#[cfg(test)]
mod tests {
    use acacia_core::AssetId;
    use acacia_loader::loader::{AssetLoader, LoadContext};
    use acacia_window::PRIMARY_WINDOW_ID;

    use super::*;

    fn state() -> UICanvasState {
        let loader = crate::UIDocumentLoader;
        let mut context = LoadContext::new(AssetId::new());
        let document = loader
            .load(
                br#"<html><body><div id="panel" data-acacia-id="panel"><span id="label">old</span><div data-action="play"><span id="child">go</span></div></div></body></html>"#,
                &mut context,
            )
            .unwrap();
        crate::systems::build_canvas_state_from_doc(
            &document,
            None,
            crate::systems::UICanvasBuildConfig {
                mode: crate::RenderMode::ScreenSpaceOverlay,
                scale_mode: crate::CanvasScaleMode::ConstantPixelSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_order: 0,
                target_camera: None,
                world_placement: None,
                reference_resolution: [960.0, 540.0],
                screen_match_mode: crate::CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: true,
                face_camera: false,
            },
        )
    }

    #[test]
    fn presentation_updates_authored_state_without_structural_mutation() {
        let mut state = state();
        let node_count = state.dom.nodes.len();

        assert_eq!(
            set_presentation_text(&mut state, "label", "new"),
            Some(true)
        );
        assert_eq!(
            set_presentation_text(&mut state, "label", "new"),
            Some(false)
        );
        assert_eq!(
            set_presentation_style(
                &mut state,
                "panel",
                UiPresentationStyleProperty::Display,
                "none"
            ),
            Some(true)
        );
        assert_eq!(
            set_presentation_class(&mut state, "panel", "active", true),
            Some(true)
        );

        let label = find_authored_node(&state.dom, "label").unwrap();
        let panel = find_authored_node(&state.dom, "panel").unwrap();
        assert_eq!(
            state.dom.nodes[label as usize].text_content.as_deref(),
            Some("new")
        );
        assert_eq!(
            state.dom.nodes[panel as usize].attribute("style:display"),
            Some("none")
        );
        assert!(state.dom.nodes[panel as usize]
            .classes
            .iter()
            .any(|class| class == "active"));
        assert_eq!(state.dom.nodes.len(), node_count);
    }

    #[test]
    fn semantic_actions_resolve_from_descendants() {
        let state = state();
        let child = find_authored_node(&state.dom, "child").unwrap();
        assert_eq!(
            action_id_for_node(&state.dom, child),
            Some(ui_action_id("play"))
        );
        assert_ne!(ui_action_id("play"), ui_action_id("load"));
        assert_eq!(ui_action_id(""), 0);
    }
}

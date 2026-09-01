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
    let changed = state.dom.direct_text_content(index).as_deref() != Some(value);
    if changed {
        let text_node = state.dom.set_text_content(index, value);
        state.dom.mark_dirty(
            text_node,
            DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
        );
        state.dom.nodes[index as usize]
            .dirty
            .insert(DirtyFlags::PAINT_DIRTY);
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
#[path = "tests/presentation/mod.rs"]
mod tests;

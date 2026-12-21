//! Live UI tree, layout geometry, interaction state, and computed style
//! inspection snapshot types and extractors.

use std::sync::OnceLock;

use acacia_core::{Entity, Rect};
use acacia_ecs::World;
use acacia_ui_core::PseudoState;
use acacia_ui_style::property::registry::longhands;
use acacia_ui_style::{ComputedStyle, Display, PointerEvents, Visibility};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::canvas::{CanvasScaleMode, RenderMode};
use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::mounted::MountedUIInstance;
use crate::systems::controls::control_kind;
use crate::systems::coordinates::{absolute_node_coordinates, content_rect};
use crate::systems::focus::is_focusable;

/// Inspection domain registered by `acacia-ui`.
pub const UI_INSPECTION_DOMAIN: &str = "acacia.ui";

/// Typed payload identifier for per-canvas live UI inspection snapshots.
pub const UI_INSPECTION_CANVAS_PAYLOAD: &str = "acacia.ui.canvas";

/// Typed payload identifier for live UI inspection query requests.
pub const UI_INSPECTION_QUERY_PAYLOAD: &str = "acacia.ui.query";

const TEXT_PREVIEW_MAX_CHARS: usize = 120;

/// Controls how much computed-style data each inspected node includes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UIStyleInspectionMode {
    /// Include only longhands whose computed value differs from initial.
    #[default]
    NonInitial,
    /// Omit per-node computed style entries from tree elements.
    SummaryOnly,
    /// Include every longhand on every returned element.
    All,
}

/// Optional filter and selection query sent with an `"acacia.ui"` inspection request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UIInspectionQuery {
    /// Restrict inspection to a single mounted canvas entity UUID.
    pub canvas_entity: Option<Uuid>,
    /// Select a mounted DOM node index for detailed computed style readback.
    pub selected_node: Option<u32>,
    /// Fallback selector (`acacia-id` or HTML `id`) for detailed computed style readback.
    pub selected_element_id: Option<String>,
    /// Per-element computed style detail level in the tree payload.
    pub style_mode: UIStyleInspectionMode,
    /// Optional case-insensitive substring filter over CSS property names.
    pub style_property_filter: Option<String>,
    /// Whether elements hidden by `display: none` are returned.
    pub include_hidden: bool,
}

impl Default for UIInspectionQuery {
    fn default() -> Self {
        Self {
            canvas_entity: None,
            selected_node: None,
            selected_element_id: None,
            style_mode: UIStyleInspectionMode::NonInitial,
            style_property_filter: None,
            include_hidden: true,
        }
    }
}

/// Wire mirror of [`RenderMode`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UICanvasRenderMode {
    ScreenSpaceOverlay,
    ScreenSpaceCamera,
    WorldSpace,
}

impl From<RenderMode> for UICanvasRenderMode {
    fn from(mode: RenderMode) -> Self {
        match mode {
            RenderMode::ScreenSpaceOverlay => Self::ScreenSpaceOverlay,
            RenderMode::ScreenSpaceCamera => Self::ScreenSpaceCamera,
            RenderMode::WorldSpace => Self::WorldSpace,
        }
    }
}

/// Wire mirror of [`CanvasScaleMode`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UICanvasScaleMode {
    ConstantPixelSize,
    ScaleWithScreenSize,
    ConstantPhysicalSize,
}

impl From<CanvasScaleMode> for UICanvasScaleMode {
    fn from(mode: CanvasScaleMode) -> Self {
        match mode {
            CanvasScaleMode::ConstantPixelSize => Self::ConstantPixelSize,
            CanvasScaleMode::ScaleWithScreenSize => Self::ScaleWithScreenSize,
            CanvasScaleMode::ConstantPhysicalSize => Self::ConstantPhysicalSize,
        }
    }
}

/// Wire snapshot of a mounted element's generational [`acacia_ui_api::UIElementId`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UIElementIdSnapshot {
    pub slot: u64,
    pub generation: u32,
}

/// Single longhand entry in an element's computed style inspection output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UIComputedStyleEntry {
    pub property: String,
    pub value: String,
    pub non_initial: bool,
    pub inherited: bool,
}

/// Full computed style readback for a selected element.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UIElementStyleDetail {
    pub node_index: u32,
    pub element_id: UIElementIdSnapshot,
    pub entries: Vec<UIComputedStyleEntry>,
}

/// Inspected live UI element snapshot within a mounted canvas.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UIElementInspection {
    pub node_index: u32,
    pub element_id: UIElementIdSnapshot,
    pub authored_id: Option<String>,
    pub id_attr: Option<String>,
    pub tag: String,
    pub classes: Vec<String>,
    pub parent_node: Option<u32>,
    pub children: Vec<u32>,
    pub depth: u32,
    pub layout_rect: Option<[f32; 4]>,
    pub content_rect: Option<[f32; 4]>,
    pub clip_rect: Option<[f32; 4]>,
    pub visible: bool,
    pub display_none: bool,
    pub interactive: bool,
    pub focused: bool,
    pub hovered: bool,
    pub pressed: bool,
    pub disabled: bool,
    pub text_preview: Option<String>,
    pub computed_styles: Vec<UIComputedStyleEntry>,
}

/// Inspected live UI canvas snapshot including its element hierarchy and optional
/// selected-element computed styles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UICanvasInspection {
    pub canvas_entity: Uuid,
    pub document_instance: u64,
    pub generation: u32,
    pub render_mode: UICanvasRenderMode,
    pub scale_mode: UICanvasScaleMode,
    pub sort_layer: u8,
    pub sort_order: i16,
    pub target_window: u64,
    pub document_asset: Option<Uuid>,
    pub document_path: Option<String>,
    pub reference_resolution: [f32; 2],
    pub viewport_size: Option<[f32; 2]>,
    pub root_node: u32,
    pub focused_node: Option<u32>,
    pub hovered_node: Option<u32>,
    pub pressed_node: Option<u32>,
    pub elements: Vec<UIElementInspection>,
    pub selected_computed_styles: Option<UIElementStyleDetail>,
}

/// Component metadata passed alongside a [`MountedUIInstance`] when snapshotting a canvas.
#[derive(Clone, Debug, Default)]
pub struct UICanvasSnapshotContext {
    pub sort_layer: u8,
    pub sort_order: i16,
    pub document_asset: Option<Uuid>,
    pub document_path: Option<String>,
    pub pressed_node: Option<Entity>,
}

fn initial_style() -> &'static ComputedStyle {
    static INITIAL: OnceLock<ComputedStyle> = OnceLock::new();
    INITIAL.get_or_init(ComputedStyle::default)
}

/// Error returned when encoding or decoding a UI inspection query or canvas payload.
#[derive(Debug)]
pub enum UIInspectionCodecError {
    EncodeQuery(acacia_binary::BinaryError),
    DecodeQuery(acacia_binary::BinaryError),
    EncodeCanvas(acacia_binary::BinaryError),
    DecodeCanvas(acacia_binary::BinaryError),
}

impl std::fmt::Display for UIInspectionCodecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EncodeQuery(error) => write!(f, "encode UI inspection query: {error}"),
            Self::DecodeQuery(error) => write!(f, "decode UI inspection query: {error}"),
            Self::EncodeCanvas(error) => write!(f, "encode UI inspection canvas: {error}"),
            Self::DecodeCanvas(error) => write!(f, "decode UI inspection canvas: {error}"),
        }
    }
}

impl std::error::Error for UIInspectionCodecError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EncodeQuery(error)
            | Self::DecodeQuery(error)
            | Self::EncodeCanvas(error)
            | Self::DecodeCanvas(error) => Some(error),
        }
    }
}

/// Encodes a [`UIInspectionQuery`] into the canonical typed payload wire format.
pub fn encode_ui_query(query: &UIInspectionQuery) -> Result<Vec<u8>, UIInspectionCodecError> {
    acacia_binary::typed_payload::encode(UI_INSPECTION_QUERY_PAYLOAD, query)
        .map_err(UIInspectionCodecError::EncodeQuery)
}

/// Decodes a [`UIInspectionQuery`] from `query`, treating an empty slice as
/// [`UIInspectionQuery::default`].
pub fn decode_ui_query(query: &[u8]) -> Result<UIInspectionQuery, UIInspectionCodecError> {
    if query.is_empty() {
        return Ok(UIInspectionQuery::default());
    }
    acacia_binary::typed_payload::decode(UI_INSPECTION_QUERY_PAYLOAD, query)
        .map_err(UIInspectionCodecError::DecodeQuery)
}

/// Encodes a [`UICanvasInspection`] into the canonical typed payload wire format.
pub fn encode_ui_canvas(canvas: &UICanvasInspection) -> Result<Vec<u8>, UIInspectionCodecError> {
    acacia_binary::typed_payload::encode(UI_INSPECTION_CANVAS_PAYLOAD, canvas)
        .map_err(UIInspectionCodecError::EncodeCanvas)
}

/// Decodes a [`UICanvasInspection`] from a typed inspection record payload.
pub fn decode_ui_canvas(payload: &[u8]) -> Result<UICanvasInspection, UIInspectionCodecError> {
    acacia_binary::typed_payload::decode(UI_INSPECTION_CANVAS_PAYLOAD, payload)
        .map_err(UIInspectionCodecError::DecodeCanvas)
}

/// Captures a structured [`UICanvasInspection`] snapshot for a single mounted canvas.
pub fn snapshot_mounted_canvas(
    world: &World,
    canvas_entity: Uuid,
    instance: &MountedUIInstance,
    context: &UICanvasSnapshotContext,
    query: &UIInspectionQuery,
) -> UICanvasInspection {
    let views = UIWorldViews::new(world);
    let view = views.tree(instance);
    let root_node = view.root();
    let filter_lower = query
        .style_property_filter
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);

    let mut elements = Vec::new();
    let mut selected_target: Option<Entity> = None;

    collect_element(
        world,
        instance,
        view,
        root_node,
        None,
        None,
        0,
        context.pressed_node,
        query,
        filter_lower.as_deref(),
        &mut selected_target,
        &mut elements,
    );

    let selected_computed_styles = selected_target.map(|entity| {
        let style = view.style(entity);
        let id = instance.identify(entity);
        UIElementStyleDetail {
            node_index: entity.index(),
            element_id: UIElementIdSnapshot {
                slot: id.slot,
                generation: id.generation,
            },
            entries: extract_styles(style, UIStyleInspectionMode::All, filter_lower.as_deref()),
        }
    });

    UICanvasInspection {
        canvas_entity,
        document_instance: instance.document_instance().value(),
        generation: instance.generation(),
        render_mode: instance.render_mode.into(),
        scale_mode: instance.scale_mode.into(),
        sort_layer: context.sort_layer,
        sort_order: context.sort_order,
        target_window: instance.target_window.0,
        document_asset: context.document_asset,
        document_path: context.document_path.clone().or_else(|| instance.document_key.clone()),
        reference_resolution: instance.reference_resolution,
        viewport_size: instance.last_layout_size,
        root_node: root_node.index(),
        focused_node: instance.focused_node.map(Entity::index),
        hovered_node: instance.hovered_node.map(Entity::index),
        pressed_node: context.pressed_node.map(Entity::index),
        elements,
        selected_computed_styles,
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_element(
    world: &World,
    instance: &MountedUIInstance,
    view: UITreeView<'_, '_>,
    entity: Entity,
    parent_node: Option<u32>,
    inherited_clip: Option<[f32; 4]>,
    depth: u32,
    pressed_node: Option<Entity>,
    query: &UIInspectionQuery,
    property_filter: Option<&str>,
    selected_target: &mut Option<Entity>,
    out: &mut Vec<UIElementInspection>,
) -> bool {
    let Some(el) = view.element(entity) else {
        return false;
    };

    let style = view.style(entity);
    let display_none = style.display == Display::None;
    if display_none && !query.include_hidden {
        return false;
    }

    let visible = !display_none && style.visibility == Visibility::Visible;
    let layout_rect = if display_none {
        None
    } else {
        absolute_node_coordinates(view, &instance.layout_tree, &instance.inline_layout, entity)
            .map(|coords| coords.canvas_border_box())
    };
    let content_rect_box = layout_rect.and_then(|border| {
        let taffy_node = view.taffy_node(entity)?;
        let rect = content_rect(
            &instance.layout_tree,
            taffy_node,
            Rect {
                x: border[0],
                y: border[1],
                width: border[2],
                height: border[3],
            },
        );
        Some([rect.x, rect.y, rect.width, rect.height])
    });

    let own_clip = layout_rect.and_then(|rect| style.overflow().clip_box(rect));
    let clip_rect = match (inherited_clip, own_clip) {
        (Some(prev), Some(box_clip)) => intersect_rect(prev, box_clip),
        (None, Some(box_clip)) => Some(box_clip),
        (prev, None) => prev,
    };

    if matches_selection(entity.index(), el.local_id.as_deref(), el.id.as_deref(), query) {
        *selected_target = Some(entity);
    }

    let out_pos = out.len();
    let elem_id = instance.identify(entity);
    let pseudo = view.pseudo_state(entity);
    let interactive = style.pointer_events != PointerEvents::None
        && (control_kind(view, entity).is_some()
            || is_focusable(view, entity)
            || crate::action_events::dispatch::has_any_entity_listener(world, entity)
            || el.authored_attribute("command").is_some());
    let focused = pseudo.contains(PseudoState::FOCUS) || instance.focused_node == Some(entity);
    let hovered = pseudo.contains(PseudoState::HOVER) || instance.hovered_node == Some(entity);
    let pressed = pseudo.contains(PseudoState::ACTIVE) || pressed_node == Some(entity);
    let disabled = view.is_disabled(entity);
    let text_preview = view.direct_text_content(entity).and_then(|text| trim_preview(&text));
    let computed_styles = extract_styles(style, query.style_mode, property_filter);

    out.push(UIElementInspection {
        node_index: entity.index(),
        element_id: UIElementIdSnapshot {
            slot: elem_id.slot,
            generation: elem_id.generation,
        },
        authored_id: el.local_id.clone(),
        id_attr: el.id.clone(),
        tag: el.tag.clone(),
        classes: view.classes(entity).to_vec(),
        parent_node,
        children: Vec::new(),
        depth,
        layout_rect,
        content_rect: content_rect_box,
        clip_rect,
        visible,
        display_none,
        interactive,
        focused,
        hovered,
        pressed,
        disabled,
        text_preview,
        computed_styles,
    });

    let mut kept_children = Vec::new();
    for &child in view.children(entity) {
        if collect_element(
            world,
            instance,
            view,
            child,
            Some(entity.index()),
            clip_rect,
            depth + 1,
            pressed_node,
            query,
            property_filter,
            selected_target,
            out,
        ) {
            kept_children.push(child.index());
        }
    }
    out[out_pos].children = kept_children;
    true
}

fn matches_selection(idx: u32, authored_id: Option<&str>, id_attr: Option<&str>, query: &UIInspectionQuery) -> bool {
    if let Some(selected) = query.selected_node {
        return selected == idx;
    }
    let Some(target) = query.selected_element_id.as_deref() else {
        return false;
    };
    authored_id == Some(target) || id_attr == Some(target)
}

fn extract_styles(
    style: &ComputedStyle,
    mode: UIStyleInspectionMode,
    property_filter: Option<&str>,
) -> Vec<UIComputedStyleEntry> {
    if mode == UIStyleInspectionMode::SummaryOnly {
        return Vec::new();
    }
    let initial = initial_style();
    let mut entries = Vec::new();
    for row in longhands() {
        let name = row.name();
        if let Some(filter) = property_filter
            && !name.contains(filter)
        {
            continue;
        }
        let non_initial = row.changed(initial, style);
        if mode == UIStyleInspectionMode::NonInitial && !non_initial {
            continue;
        }
        let Some(decl) = row.computed_declaration(style) else {
            continue;
        };
        entries.push(UIComputedStyleEntry {
            property: name.to_string(),
            value: decl.format_css(),
            non_initial,
            inherited: row.is_inherited(),
        });
    }
    entries
}

fn trim_preview(text: &str) -> Option<String> {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    if collapsed.chars().count() <= TEXT_PREVIEW_MAX_CHARS {
        return Some(collapsed);
    }
    let mut out: String = collapsed.chars().take(TEXT_PREVIEW_MAX_CHARS - 3).collect();
    out.push_str("...");
    Some(out)
}

fn intersect_rect(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 4]> {
    let left = a[0].max(b[0]);
    let top = a[1].max(b[1]);
    let right = (a[0] + a[2]).min(b[0] + b[2]);
    let bottom = (a[1] + a[3]).min(b[1] + b[3]);
    Some([left, top, (right - left).max(0.0), (bottom - top).max(0.0)])
}

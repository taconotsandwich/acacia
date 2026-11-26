use std::collections::HashMap;
use std::ops::Deref;

use acacia_ecs::{Borrow, Resource, World};
use acacia_ui_api::{
    UiActionModifiers, UiActionPayload, UiActionPayloadData, UiActionScroll, UiEventId, UiEventKey,
    UiEventPhase, UiPropertyId, UiValue,
};
use acacia_ui_paint::UiScreenCameraAuthoringPreview;
use acacia_window::WindowId;

use crate::action_stream::{UiActionListener, UiActionSource, UiActionStream};
use crate::mounted::{MountedDom, MountedUiInstance};

mod accessibility;
pub(crate) mod animation;
mod canvas_sync;
pub(crate) mod caret;
pub(crate) mod controls;
pub(crate) mod coordinates;
pub(crate) mod inline_layout;
mod input;
pub(crate) mod layout;
mod motion;
mod motion_events;
pub(crate) mod mount;
mod paint;
pub(crate) use paint::image_values::ui_object_image_layout;
pub(crate) mod focus;
mod focus_actions;
pub(crate) mod popup;
pub(crate) mod scroll;
pub(crate) mod selection_actions;
mod semantics;
pub(crate) mod style;
mod surface;
mod text;
pub(crate) mod transitions;

/// Visit `parent`'s children in the order they paint and are hit-tested in:
/// the one visual order layout also walks, with `z-index` layered on top.
///
/// The z-index sort is stable, so siblings on the same layer keep the visual
/// order the traversal handed them.
fn for_each_child_in_paint_order(view: MountedDom<'_>, parent: u32, mut visit: impl FnMut(u32)) {
    let children = view.visual_children(parent);
    let Some(&first) = children.first() else {
        return;
    };
    let first_order = view.style(first).z_index.paint_order();
    if children
        .iter()
        .skip(1)
        .all(|child| view.style(*child).z_index.paint_order() == first_order)
    {
        for &child in children {
            visit(child);
        }
        return;
    }

    let mut ordered = children.to_vec();
    ordered.sort_by_key(|child| view.style(*child).z_index.paint_order());
    for child in ordered {
        visit(child);
    }
}

#[cfg(test)]
use crate::canvas::{CanvasScaleMode, CanvasScreenMatchMode};
#[cfg(test)]
use crate::canvas_state::UiFontAssets;
#[cfg(test)]
use crate::dom::DomTree;
#[cfg(test)]
use crate::geometry_cache::NodeGeometry;
#[cfg(test)]
use crate::mounted::UiDocumentStore;
#[cfg(test)]
use crate::{css_loader::CascadingStyleSheets, transition};
#[cfg(test)]
use acacia_loader::AssetServer;
#[cfg(test)]
use acacia_ui_layout::{DirtyFlags, computed_to_taffy};
#[cfg(test)]
use acacia_ui_paint::{
    BatchKind, ClipId, UiDrawList, UiOverlayDrawList, UiScreenCameraDrawList, UiTextInstance,
    UiWorldSpaceDrawList,
};
#[cfg(test)]
use acacia_ui_style::{Display, MediaEnvironment, TextAlign, Viewport};
#[cfg(test)]
use acacia_ui_text::{FontSystem, GlyphAtlas, ShapedText};
#[cfg(test)]
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};
pub use accessibility::ui_accessibility_publish_system;
pub use animation::ui_animation_system;
#[cfg(test)]
use animation::{mount_for_node, tick_animations_for_canvas};
#[cfg(test)]
use canvas_sync::UiCanvasSyncScratch;
use canvas_sync::mark_canvas_layout_dirty;
pub(crate) use canvas_sync::resolve_css_href;
pub use canvas_sync::{
    UICanvasBuildConfig, build_canvas_state_from_doc, replace_canvas_state_document,
    ui_canvas_sync_system,
};
pub use focus::{UiFocusModality, UiFocusScopeFrame, UiFocusScopeKind};
#[cfg(test)]
use input::canvas_pointer_position;
pub use input::{
    UiPointerCapture, canvas_position_from_window, hit_test_canvas_at, hit_test_canvas_from_window,
    ui_accessibility_action_system, ui_input_system,
};
pub use layout::ui_layout_system;
use layout::{
    authoring_screen_camera_target, canvas_layout_size, canvas_screen_rect,
    canvas_window_placement, screen_camera_viewport_for_state, screen_camera_viewports_into,
    window_logical_sizes_into, window_physical_size_scales_into, window_safe_areas_into,
    window_scale_factors_into,
};
#[cfg(test)]
use layout::{
    canvas_viewport_size, screen_space_rect, text_direction, text_measure_key, width_bucket,
};
pub use motion::ui_motion_frame_system;
pub use paint::ui_paint_system;
#[cfg(test)]
use paint::{build_nine_slice, line_text_offset_x};
pub use popup::{ui_popup_placement_system, ui_popup_state_system};
pub use semantics::ui_semantics_system;
#[cfg(test)]
use style::resolve_styles_for_canvas;
pub use style::{
    UiMediaPreferences, ui_css_load_system, ui_css_restyle_system, ui_style_resolution_system,
};
pub use surface::ui_surface_layout_system;
pub use text::{ui_font_asset_sync_system, ui_text_shaping_system};
pub(crate) use transitions::UiTransitionScratch;
#[cfg(test)]
use transitions::tick_transitions_for_canvas;
pub use transitions::ui_transition_system;

/// Open a new UI action frame. Runs at the start of EarlyUpdate, immediately
/// before input routing, so the actions this frame's input produces carry this
/// frame's number and every consumer from `Update` onwards reads them in the
/// producing frame. Earlier frames stay retained until they leave the stream's
/// bounded window, so a cursor read still reaches the mount actions the
/// previous frame's LateUpdate published.
pub fn ui_action_stream_begin_frame_system(world: &mut World) {
    if let Some(stream) = world.get_resource_mut::<UiActionStream>() {
        stream.begin_frame();
    }
    selection_actions::flush_world(world);
}

#[derive(Default, Clone)]
pub struct UiFrameContext {
    window_sizes: HashMap<WindowId, (f32, f32)>,
    window_scales: HashMap<WindowId, f32>,
    window_safe_areas: HashMap<WindowId, acacia_ui_style::SafeArea>,
    camera_viewports: HashMap<acacia_core::Entity, acacia_ui_paint::UiCameraViewport>,
    authoring_preview: Option<UiScreenCameraAuthoringPreview>,
}

impl Resource for UiFrameContext {}

impl UiFrameContext {
    fn rebuild(&mut self, world: &World) {
        window_logical_sizes_into(world, &mut self.window_sizes);
        window_scale_factors_into(world, &mut self.window_scales);
        window_safe_areas_into(world, &mut self.window_safe_areas);
        screen_camera_viewports_into(world, &mut self.camera_viewports);
        self.authoring_preview = world
            .get_resource::<UiScreenCameraAuthoringPreview>()
            .map(|preview| preview.clone());
    }

    fn from_world(world: &World) -> Self {
        let mut context = Self::default();
        context.rebuild(world);
        context
    }

    /// Display scale of `window` in physical pixels per logical pixel. Windows
    /// this frame context does not know report 1.0, the scale at which logical
    /// and physical pixels coincide.
    pub(super) fn window_scale(&self, window: WindowId) -> f32 {
        self.window_scales.get(&window).copied().unwrap_or(1.0)
    }

    /// How far in from each edge of `window` the platform leaves a document
    /// free to be read. Windows this frame context does not know report
    /// nothing drawn over them, which is what every desktop window reports.
    pub(super) fn window_safe_area(&self, window: WindowId) -> acacia_ui_style::SafeArea {
        self.window_safe_areas
            .get(&window)
            .copied()
            .unwrap_or(acacia_ui_style::SafeArea::ZERO)
    }
}

pub fn ui_frame_context_system(world: &mut World) {
    let mut context = world
        .remove_resource::<UiFrameContext>()
        .unwrap_or_default();
    context.rebuild(world);
    world.insert_resource(context);
}

enum UiFrameContextRead<'a> {
    Guard(Borrow<'a, UiFrameContext>),
    Owned(Box<UiFrameContext>),
}

impl Deref for UiFrameContextRead<'_> {
    type Target = UiFrameContext;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Guard(context) => context,
            Self::Owned(context) => context,
        }
    }
}

pub(super) fn ui_frame_context(world: &World) -> impl Deref<Target = UiFrameContext> + '_ {
    match world.get_resource::<UiFrameContext>() {
        Some(context) => UiFrameContextRead::Guard(context),
        None => UiFrameContextRead::Owned(Box::new(UiFrameContext::from_world(world))),
    }
}

/// Where one node's border box sits on its window, in logical window pixels.
///
/// The pointer path maps a window position onto a canvas through a canvas'
/// placement and the size its layout was measured against; this is the way
/// back out for a box the layout already placed. A world-space canvas is not a
/// rectangle on any window and answers nothing, which is the same answer the
/// pointer path gives it, and so does a node the layout has not placed.
pub(crate) fn node_window_rect(
    world: &World,
    state: &crate::mounted::MountedUiInstance,
    node: u32,
) -> Option<[f32; 4]> {
    let layout = state.layout_rect(node)?;
    let (placement, (layout_width, layout_height)) = canvas_window_frame(world, state)?;
    if layout_width <= 0.0 || layout_height <= 0.0 {
        return None;
    }
    let horizontal = placement[2] / layout_width;
    let vertical = placement[3] / layout_height;
    Some([
        placement[0] + layout.x * horizontal,
        placement[1] + layout.y * vertical,
        layout.width * horizontal,
        layout.height * vertical,
    ])
}

/// Where a canvas sits on its window, and the size its layout was measured
/// against: the two things that carry a laid-out box onto the window.
pub(crate) fn canvas_window_frame(
    world: &World,
    state: &crate::mounted::MountedUiInstance,
) -> Option<([f32; 4], (f32, f32))> {
    let frame_context = ui_frame_context(world);
    let (placement, (viewport_width, viewport_height)) = canvas_window_placement(
        state,
        &frame_context.window_sizes,
        frame_context.authoring_preview.as_ref(),
        &frame_context.camera_viewports,
    )?;
    Some((
        placement,
        canvas_layout_size(state, viewport_width, viewport_height),
    ))
}

// ---------------------------------------------------------------------------
// Input: hit-test mouse against layout rects, update pseudo-state
// ---------------------------------------------------------------------------

/// Publish one semantic action, when the world holds an action stream.
///
/// The payload must be the one the event's table row names; the stream
/// refuses any other pair rather than encoding a record no decoder would
/// accept.
pub(super) fn push_ui_event(
    stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    source: UiActionSource,
    window: WindowId,
    key: UiEventKey,
    modifiers: UiActionModifiers,
    payload: UiActionPayloadData,
) {
    let Some(stream) = stream else {
        return;
    };
    stream.push(
        canvas,
        source,
        window.0,
        key,
        modifiers,
        UiActionPayload::new(payload),
    );
}

/// Publish what the box `node` took from a scroll, and leave it unsettled
/// until it says it came to rest.
///
/// A wheel, a pan, a scrollbar, a stepping key and a scroll into view all end
/// up here, so what reaches a consumer is the pixels a box moved by rather than
/// the movement something asked of it -- and a programmatic scroll is reported
/// the way a person's is, as every other programmatic move already is. Every
/// box published here is followed by one `End` once nothing moves or holds
/// it.
pub(crate) fn push_scroll(
    stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    state: &mut MountedUiInstance,
    node: u32,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    delta: [f32; 2],
) {
    push_ui_event(
        stream,
        canvas,
        UiActionSource::new(state, node),
        window,
        UiEventId::Scroll.at(UiEventPhase::Update),
        modifiers,
        UiActionPayloadData::Scroll(UiActionScroll {
            delta_x: delta[0],
            delta_y: delta[1],
        }),
    );
    scroll::wheel::rest::moved(state, node);
}

/// Publish a control's new text. The text is copied into the producing frame's
/// arena; a frame whose arena is full publishes no action rather than one
/// naming bytes it does not hold.
pub(crate) fn push_text_changed(
    stream: &mut UiActionStream,
    canvas: acacia_core::Entity,
    source: UiActionSource,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    text: &str,
) {
    let Some(text) = stream.push_text(text) else {
        return;
    };
    push_ui_event(
        Some(stream),
        canvas,
        source,
        window,
        UiEventKey::change(UiPropertyId::TEXT),
        modifiers,
        UiActionPayloadData::Value(UiValue::text(text)),
    );
}

/// The modifier keys a window reported, as an action states them.
pub(crate) fn action_modifiers(facts: acacia_window::WindowKeyModifiers) -> UiActionModifiers {
    let mut modifiers = UiActionModifiers::EMPTY;
    for (active, bit) in [
        (facts.shift, UiActionModifiers::SHIFT),
        (facts.control, UiActionModifiers::CONTROL),
        (facts.alt, UiActionModifiers::ALT),
        (facts.meta, UiActionModifiers::META),
    ] {
        if active {
            modifiers = modifiers.with(bit);
        }
    }
    modifiers
}

impl UiActionSource {
    /// The source `node` of `instance` is, and the ancestors that hear its
    /// events or end their way up.
    pub fn new(instance: &crate::mounted::MountedUiInstance, node: u32) -> Self {
        let nodes = &instance.dom.nodes;
        let mut source = Self::addressed(instance, node);
        let mut ancestor = nodes[node as usize].parent;
        while let Some(index) = ancestor {
            let authored = &nodes[index as usize];
            if authored.on_events != 0 || authored.stop_events != 0 {
                source.listeners.push(UiActionListener {
                    hears: authored.on_events,
                    source: Self::addressed(instance, index),
                });
            }
            ancestor = authored.parent;
        }
        source
    }

    /// `node` of `instance` as the element a record is addressed to.
    fn addressed(instance: &crate::mounted::MountedUiInstance, node: u32) -> Self {
        let authored = &instance.dom.nodes[node as usize];
        let collection = instance.projected_item(node).and_then(|(view, item)| {
            let projection = instance.collections.projection(view)?;
            let root = projection.items[item].root;
            Some((
                instance.identify(instance.collection_views[view].element),
                instance.nodes[root as usize].item_key.clone()?,
            ))
        });
        Self {
            node,
            element: instance.identify(node),
            authored_id: authored
                .local_id
                .as_ref()
                .or(authored.id.as_ref())
                .cloned()
                .unwrap_or_default(),
            collection,
            stop: authored.stop_events,
            listeners: Vec::new(),
        }
    }
}

#[cfg(test)]
#[path = "tests/systems/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/systems/stacking_tests/mod.rs"]
mod stacking_tests;

#[cfg(test)]
#[path = "tests/systems/grid_placement/mod.rs"]
mod grid_placement;

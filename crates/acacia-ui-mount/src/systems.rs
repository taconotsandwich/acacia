use std::collections::HashMap;
use std::ops::Deref;

use acacia_core::{Entity, Rect};
use acacia_ecs::{Borrow, Resource, World};
use acacia_ui_api::{
    UIActionModifiers, UIActionPayload, UIActionPayloadData, UIActionScroll, UIEventId, UIEventKey, UIEventPhase,
    UIPropertyId, UIValue,
};
use acacia_ui_paint::UIScreenCameraAuthoringPreview;
use acacia_window::WindowId;

use crate::action_events::{UIActionSink, UIActionSource};
use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::mounted::MountedUIInstance;

pub mod accessibility;
pub mod bindings;
pub mod canvas_sync;
pub mod caret;
pub mod controls;
pub mod coordinates;
pub mod focus;
mod focus_actions;
pub mod geometry;
pub mod hit_test;
pub mod inert;
pub mod inline_layout;
pub mod layout;
pub mod motion;
pub(crate) mod motion_events;
pub mod mount;
pub mod popup;
pub mod scroll;
pub mod selection_actions;
pub mod semantics;
pub mod style;
pub mod surface;
pub mod text;
pub mod window_hit;

/// Elapsed seconds on `clock` in `time`, or `0.0` when absent.
pub fn clock_time_secs(time: Option<&acacia_app::Time>, clock: acacia_core::ClockId) -> f64 {
    time.and_then(|time| time.clock(clock))
        .map_or(0.0, |state| state.elapsed_secs)
}

/// Active scale multiplier on `clock` (`!paused && scale > 0.0`), or `Some(1.0)` when `time` is absent.
pub fn active_clock_scale(time: Option<&acacia_app::Time>, clock: acacia_core::ClockId) -> Option<f32> {
    match time {
        None => Some(1.0),
        Some(time) => time
            .clock(clock)
            .filter(|state| !state.paused && state.scale > 0.0)
            .map(|state| state.scale),
    }
}

/// Visit `parent`'s children in the order they paint and are hit-tested in:
/// the one visual order layout also walks, with `z-index` layered on top.
///
/// The z-index sort is stable, so siblings on the same layer keep the visual
/// order the traversal handed them.
pub fn for_each_child_in_paint_order(view: UITreeView<'_, '_>, parent: Entity, mut visit: impl FnMut(Entity)) {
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
use crate::canvas_state::UIFontAssets;
#[cfg(test)]
use crate::css_loader::CascadingStyleSheets;
#[cfg(test)]
use crate::geometry_cache::NodeGeometry;
#[cfg(test)]
use crate::mounted::UIDocumentStore;
#[cfg(test)]
use acacia_loader::AssetServer;
#[cfg(test)]
use acacia_text::GlyphAtlas;
#[cfg(test)]
use acacia_ui_core::dom::DomTree;
#[cfg(test)]
use acacia_ui_layout::{DirtyFlags, computed_to_taffy};
#[cfg(test)]
use acacia_ui_style::{Display, MediaEnvironment};
#[cfg(test)]
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};
pub use accessibility::ui_accessibility_publish_system;
pub use bindings::{UIBindingChangeReaders, ui_binding_sync_system};
#[cfg(test)]
use canvas_sync::UICanvasSyncScratch;
use canvas_sync::mark_canvas_layout_dirty;
pub use canvas_sync::resolve_css_href;
pub use canvas_sync::{
    UICanvasBuildConfig, build_canvas_state_from_doc, replace_canvas_state_document, ui_canvas_sync_system,
};
pub use focus::{UIFocusModality, UIFocusScopeFrame, UIFocusScopeKind};
pub use hit_test::{canvas_position_from_window, hit_test_canvas_at, hit_test_canvas_from_window};
pub use layout::ui_layout_system;
use layout::{
    authoring_screen_camera_target, canvas_layout_size, canvas_window_placement, screen_camera_viewport_for_state,
    screen_camera_viewports_into, window_logical_sizes_into, window_physical_size_scales_into, window_safe_areas_into,
    window_scale_factors_into,
};
#[cfg(test)]
use layout::{canvas_viewport_size, screen_space_rect, text_direction, text_measure_key, width_bucket};
pub use motion::ui_motion_frame_system;
pub use popup::{ui_popup_placement_system, ui_popup_state_system};
pub use semantics::ui_semantics_system;
#[cfg(test)]
use style::resolve_styles_for_canvas;
pub use style::{ui_css_load_system, ui_css_restyle_system, ui_style_resolution_system};
pub use surface::ui_surface_layout_system;
pub use text::{ui_font_asset_sync_system, ui_text_shaping_system};

/// Open a new UI action frame. Runs at the start of EarlyUpdate, immediately
/// before input routing, so the actions this frame's input produces carry this
/// frame's number and every consumer from `Update` onwards reads them in the
/// producing frame. Earlier frames stay retained until they leave the stream's
/// bounded window, so a cursor read still reaches the mount actions the
/// previous frame's LateUpdate published.
/// Flush pending selection action dispatches at the start of EarlyUpdate.
/// The unified [`acacia_events::EngineEventQueue`] advances its frame window
/// automatically in `App::run_frame`.
pub fn ui_selection_actions_flush_system(world: &mut World) {
    selection_actions::flush_world(world);
}

#[derive(Default, Clone)]
pub struct UIFrameContext {
    pub window_sizes: HashMap<WindowId, (f32, f32)>,
    window_scales: HashMap<WindowId, f32>,
    window_safe_areas: HashMap<WindowId, acacia_ui_style::SafeArea>,
    window_keyboard_insets: HashMap<WindowId, f32>,
    window_color_schemes: HashMap<WindowId, acacia_ui_style::ColorScheme>,
    pub camera_viewports: HashMap<acacia_core::Entity, acacia_render::CameraViewport>,
    pub camera_target_sizes: HashMap<acacia_core::Entity, [u32; 2]>,
    pub main_window_camera: Option<acacia_core::Entity>,
    pub authoring_preview: Option<UIScreenCameraAuthoringPreview>,
}

impl Resource for UIFrameContext {}

impl UIFrameContext {
    fn rebuild(&mut self, world: &World) {
        window_logical_sizes_into(world, &mut self.window_sizes);
        window_scale_factors_into(world, &mut self.window_scales);
        window_safe_areas_into(world, &mut self.window_safe_areas);
        layout::window_keyboard_insets_into(world, &mut self.window_keyboard_insets);
        layout::window_color_schemes_into(world, &mut self.window_color_schemes);
        screen_camera_viewports_into(world, &mut self.camera_viewports, &mut self.camera_target_sizes);
        self.main_window_camera = acacia_render::window_main_camera(world);
        self.authoring_preview = world
            .get_resource::<UIScreenCameraAuthoringPreview>()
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
    pub fn window_scale(&self, window: WindowId) -> f32 {
        self.window_scales.get(&window).copied().unwrap_or(1.0)
    }

    /// How far in from each edge of `window` the platform leaves a document
    /// free to be read. Windows this frame context does not know report
    /// nothing drawn over them, which is what every desktop window reports.
    pub(super) fn window_keyboard_inset(&self, window: WindowId) -> f32 {
        self.window_keyboard_insets.get(&window).copied().unwrap_or(0.0)
    }

    pub(super) fn window_safe_area(&self, window: WindowId) -> acacia_ui_style::SafeArea {
        self.window_safe_areas
            .get(&window)
            .copied()
            .unwrap_or(acacia_ui_style::SafeArea::ZERO)
    }

    pub(super) fn window_color_scheme(&self, window: WindowId) -> Option<acacia_ui_style::ColorScheme> {
        self.window_color_schemes.get(&window).copied()
    }
}

pub fn ui_frame_context_system(world: &mut World) {
    let mut context = world.remove_resource::<UIFrameContext>().unwrap_or_default();
    context.rebuild(world);
    {
        let resources = world.resources();
        let time = resources.borrow::<acacia_app::Time>();
        if let Some(mut store) = resources.borrow_mut::<crate::mounted::UIDocumentStore>() {
            for (_, state) in store.iter_mut() {
                state.scroll_clock_secs = clock_time_secs(time.as_deref(), state.clock);
                state.target_pixel_scale = layout::canvas_target_pixel_scale(state, &context);
            }
        }
    }
    world.insert_resource(context);
}

enum UIFrameContextRead<'a> {
    Guard(Borrow<'a, UIFrameContext>),
    Owned(Box<UIFrameContext>),
}

impl Deref for UIFrameContextRead<'_> {
    type Target = UIFrameContext;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Guard(context) => context,
            Self::Owned(context) => context,
        }
    }
}

pub fn ui_frame_context(world: &World) -> impl Deref<Target = UIFrameContext> + '_ {
    match world.get_resource::<UIFrameContext>() {
        Some(context) => UIFrameContextRead::Guard(context),
        None => UIFrameContextRead::Owned(Box::new(UIFrameContext::from_world(world))),
    }
}

/// Where one node's border box sits on its window, in logical window pixels.
///
/// The pointer path maps a window position onto a canvas through a canvas'
/// placement and the size its layout was measured against; this is the way
/// back out for a box the layout already placed. A world-space canvas is not a
/// rectangle on any window and answers nothing, which is the same answer the
/// pointer path gives it, and so does a node the layout has not placed.
pub fn node_window_rect(world: &World, state: &crate::mounted::MountedUIInstance, node: Entity) -> Option<[f32; 4]> {
    window_rect(state.layout_rect(world, node)?, canvas_window_frame(world, state)?)
}

/// `layout`, a box in canvas space, on the window [`canvas_window_frame`]
/// places the canvas on.
pub fn window_rect(layout: Rect, (placement, layout_size): ([f32; 4], (f32, f32))) -> Option<[f32; 4]> {
    let (layout_width, layout_height) = layout_size;
    if layout_width <= 0.0 || layout_height <= 0.0 {
        return None;
    }
    let horizontal = placement[2] / layout_width;
    let vertical = placement[3] / layout_height;
    Some([
        placement[0] + layout.x() * horizontal,
        placement[1] + layout.y() * vertical,
        layout.width() * horizontal,
        layout.height() * vertical,
    ])
}

/// Where a canvas sits on its window, and the size its layout was measured
/// against: the two things that carry a laid-out box onto the window.
pub fn canvas_window_frame(world: &World, state: &crate::mounted::MountedUIInstance) -> Option<([f32; 4], (f32, f32))> {
    let frame_context = ui_frame_context(world);
    let (placement, (viewport_width, viewport_height)) = canvas_window_placement(state, &frame_context)?;
    Some((placement, canvas_layout_size(state, viewport_width, viewport_height)))
}

// ---------------------------------------------------------------------------
// Input: hit-test mouse against layout rects, update pseudo-state
// ---------------------------------------------------------------------------

/// Publish one semantic action, when the world holds an action stream.
///
/// The payload must be the one the event's table row names; the stream
/// refuses any other pair rather than encoding a record no decoder would
/// accept.
#[allow(clippy::too_many_arguments)]
pub fn push_ui_event(
    world: &World,
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    source: UIActionSource,
    window: WindowId,
    key: UIEventKey,
    modifiers: UIActionModifiers,
    payload: UIActionPayloadData,
) {
    let Some(stream) = stream else {
        return;
    };
    stream.push_mounted(
        world,
        state,
        canvas,
        source,
        window.0,
        key,
        modifiers,
        UIActionPayload::new(payload),
    );
}

#[allow(clippy::too_many_arguments)]
pub fn push_node_event(
    world: &World,
    stream: Option<&mut UIActionSink<'_>>,
    state: &MountedUIInstance,
    canvas: Entity,
    node: Entity,
    window: WindowId,
    key: UIEventKey,
    modifiers: UIActionModifiers,
    payload: UIActionPayloadData,
) {
    let Some(stream) = stream else {
        return;
    };
    stream.push_node(
        world,
        state,
        canvas,
        node,
        window.0,
        key,
        modifiers,
        UIActionPayload::new(payload),
    );
}

#[allow(clippy::too_many_arguments)]
pub fn push_scroll(
    world: &World,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    state: &mut MountedUIInstance,
    node: Entity,
    window: WindowId,
    modifiers: UIActionModifiers,
    delta: [f32; 2],
) {
    push_node_event(
        world,
        stream,
        state,
        canvas,
        node,
        window,
        UIEventId::Scroll.at(UIEventPhase::Update),
        modifiers,
        UIActionPayloadData::Scroll(UIActionScroll {
            delta_x: delta[0],
            delta_y: delta[1],
        }),
    );
    scroll::wheel::rest::moved(state, node);
}

#[allow(clippy::too_many_arguments)]
pub fn push_text_input(
    world: &World,
    state: &MountedUIInstance,
    stream: &mut UIActionSink<'_>,
    canvas: Entity,
    source: UIActionSource,
    window: WindowId,
    modifiers: UIActionModifiers,
    text: &str,
) {
    push_ui_event(
        world,
        state,
        Some(stream),
        canvas,
        source,
        window,
        UIEventKey::input(UIPropertyId::TEXT),
        modifiers,
        UIActionPayloadData::Value(UIValue::Text(text.to_owned())),
    );
}

#[allow(clippy::too_many_arguments)]
pub fn push_text_changed(
    world: &World,
    state: &MountedUIInstance,
    stream: &mut UIActionSink<'_>,
    canvas: Entity,
    source: UIActionSource,
    window: WindowId,
    modifiers: UIActionModifiers,
    text: &str,
) {
    push_ui_event(
        world,
        state,
        Some(stream),
        canvas,
        source,
        window,
        UIEventKey::change(UIPropertyId::TEXT),
        modifiers,
        UIActionPayloadData::Value(UIValue::Text(text.to_owned())),
    );
}

/// The modifier keys a window reported, as an action states them.
pub fn action_modifiers(facts: acacia_window::WindowKeyModifiers) -> UIActionModifiers {
    let mut modifiers = UIActionModifiers::EMPTY;
    for (active, bit) in [
        (facts.shift, UIActionModifiers::SHIFT),
        (facts.control, UIActionModifiers::CONTROL),
        (facts.alt, UIActionModifiers::ALT),
        (facts.meta, UIActionModifiers::META),
    ] {
        if active {
            modifiers |= bit;
        }
    }
    modifiers
}

impl UIActionSource {
    /// The target `node` of `instance` and its ancestor path from direct parent
    /// to root (excluding synthesized `<select>` picker nodes).
    pub fn new(world: &World, instance: &MountedUIInstance, node: Entity) -> Self {
        let mut source = Self::addressed(world, instance, node);
        source.ancestors = Self::ancestors_of(world, instance, node);
        source
    }

    pub(crate) fn ancestors_of(world: &World, instance: &MountedUIInstance, node: Entity) -> Vec<Entity> {
        let views = UIWorldViews::new(world);
        let view = views.tree(instance);
        let mut ancestors = Vec::new();
        let mut ancestor = view.parent(node);
        while let Some(index) = ancestor {
            if !view.is_live(index) {
                break;
            }
            if !view.is_select_picker(index) {
                ancestors.push(index);
            }
            ancestor = view.parent(index);
        }
        ancestors
    }

    fn addressed(world: &World, instance: &MountedUIInstance, node: Entity) -> Self {
        let collection = instance.projected_item(node).and_then(|(view_idx, item)| {
            let projection = instance.collections.projection(view_idx)?;
            let root = projection.mounted[item].1.root;
            Some((
                instance.collection_views[view_idx].element,
                world.get::<crate::components::UIElement>(root)?.item_key.clone()?,
            ))
        });
        let authored_id = world
            .get::<crate::components::UIElement>(node)
            .and_then(|el| el.authored_id().map(str::to_owned))
            .unwrap_or_default();
        Self {
            node,
            authored_id,
            collection,
            ancestors: Vec::new(),
        }
    }
}

#[cfg(test)]
#[path = "tests/systems/mod.rs"]
mod tests;

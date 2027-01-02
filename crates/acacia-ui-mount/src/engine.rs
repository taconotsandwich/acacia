//! Engine-internal DOM constructors, shell helpers and media preference
//! state excluded from `script`.

use acacia_loader::Handle;
use acacia_node::NodeAsset;
use std::time::Duration;

use acacia_core::Entity;
use acacia_ecs::{World, WorldAccess};
use acacia_ui_api::{DomRect, UICommandError};
use acacia_ui_style::{ColorScheme, HoverKind, PointerPrecision};
use glam::Vec2;

use crate::dom::api::{Document, Element, PushDomOp};
use crate::dom::ops::{get_bounding_client_rect, show_modal, show_popover};
use crate::media_preferences::{UIMediaPreferences, UIMediaPreferencesError, positive_finite};
use crate::presentation::{check, presentation_number, set_presentation_number};

/// The loaded asset a canvas holds, for the engine code that loads and reads
/// it. Scripts name assets by reference.
pub trait UICanvasDocumentHandle: Sized {
    fn document_id_handle(&self) -> &Handle<NodeAsset>;

    fn set_document_id_handle(&mut self, document_id: Handle<NodeAsset>);

    #[must_use]
    fn with_document_id_handle(mut self, document_id: Handle<NodeAsset>) -> Self {
        self.set_document_id_handle(document_id);
        self
    }
}

impl UICanvasDocumentHandle for crate::UICanvas {
    fn document_id_handle(&self) -> &Handle<NodeAsset> {
        &self.document_id
    }

    fn set_document_id_handle(&mut self, document_id: Handle<NodeAsset>) {
        self.document_id = document_id;
    }
}

/// Set `canvas`'s target camera by raw entity for engine tests and hydration
/// paths that already hold a validated or fixture camera entity.
pub fn set_canvas_target_camera(canvas: &mut crate::UICanvas, target_camera: Option<Entity>) {
    canvas.target_camera = target_camera;
}

/// The typed placement of `node` when it is a live 2D or 3D node, or `None`.
pub fn world_placement_of(world: &World, node: Entity) -> Option<crate::UIWorldPlacement> {
    use acacia_node::NodeDimension;

    matches!(
        acacia_node::node_dimension(world, node),
        Some(NodeDimension::D2 | NodeDimension::D3)
    )
    .then(|| crate::UIWorldPlacement::from_entity_unchecked(node))
}

/// Name `entity` as a placement without looking at it, for engine code that
/// has judged it already or decodes an authored scene.
pub const fn world_placement_from_entity_unchecked(entity: Entity) -> crate::UIWorldPlacement {
    crate::UIWorldPlacement::from_entity_unchecked(entity)
}

/// Construct a direct [`Document`] over exclusive `&mut World` access.
pub fn document_from_world(world: &mut World, canvas: Entity) -> Document<'_> {
    Document::from_world(world, canvas)
}

/// Construct a deferred-write [`Document`] over shared [`WorldAccess`] and a
/// host command seam (used by `ScriptCtx::ui_document`).
pub fn document_deferred(world: WorldAccess<'_>, canvas: Entity, push: PushDomOp) -> Document<'_> {
    Document::from_deferred(world, canvas, push)
}

/// Current mount generation of `document`, or `None` when unmounted.
pub fn document_generation(document: &Document<'_>) -> Option<u32> {
    document.with_instance(|_, state| state.generation())
}

/// Target window id of `document`, or `None` when unmounted.
pub fn document_window(document: &Document<'_>) -> Option<acacia_core::WindowId> {
    document.with_instance(|_, state| state.target_window)
}

/// Bounding rectangle in logical window coordinates, or `None` before layout.
pub fn element_layout_rect(element: &Element<'_, '_>) -> Option<DomRect> {
    element
        .doc
        .with_instance(|world, state| get_bounding_client_rect(world, state, element.entity).ok())
        .flatten()
}

/// Scroll extent `(width, height)` of `element` in logical pixels.
pub fn element_scroll_extent(element: &Element<'_, '_>) -> Vec2 {
    element.scroll_extent_internal()
}

/// Whether keyboard focus lies inside `element` or a mounted child canvas.
pub fn element_focus_within(element: &Element<'_, '_>) -> bool {
    element.focus_within_internal()
}

/// Read numeric control value (slider, split view, progress, number input).
pub fn element_number(element: &Element<'_, '_>) -> Result<f64, UICommandError> {
    element
        .doc
        .with_instance(|world, state| presentation_number(world, state, element.entity))
        .unwrap_or(Err(UICommandError::UnknownElement))
}

/// Write numeric control value (slider, split view, progress, number input).
pub fn set_element_number(element: &Element<'_, '_>, value: f64) -> Result<(), UICommandError> {
    element.check_queued(|_, _| check::number(value))?;
    element.write("set_element_number", move |world, state, entity| {
        set_presentation_number(world, state, entity, value)
    })
}

/// Open a popover element anchored to `anchor`.
pub fn show_popover_at(element: &Element<'_, '_>, anchor: Option<Entity>) -> Result<(), UICommandError> {
    let canvas = element.doc.canvas();
    let entity = element.entity;
    element.doc.write("show_popover_at", Some(entity), move |world| {
        show_popover(world, canvas, entity, anchor)
    })
}

/// Open a modal dialog element anchored to `anchor`.
pub fn show_modal_at(element: &Element<'_, '_>, anchor: Option<Entity>) -> Result<(), UICommandError> {
    let canvas = element.doc.canvas();
    let entity = element.entity;
    element.doc.write("show_modal_at", Some(entity), move |world| {
        show_modal(world, canvas, entity, anchor)
    })
}

/// Ask the app's [`acacia_app::FrameDemand`] for an update after `delay`.
pub fn request_update_after(document: &Document<'_>, delay: Duration) {
    document.with_world(|world| {
        if let Some(demand) = world.get_resource::<acacia_app::FrameDemand>() {
            if delay.is_zero() {
                demand.request_update();
            } else {
                demand.request_update_after(delay);
            }
        }
    });
}

/// The engine side of [`UIMediaPreferences`]: what the surface reports of
/// the reader's pointer, hover and color scheme, and the layers the reader's
/// text scale and reduced motion resolve through.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UIMediaPreferencesState {
    /// What the reader points with.
    pub pointer: PointerPrecision,
    /// Whether the reader can hover.
    pub hover: HoverKind,
    /// The reader's preferred color scheme where no window reports one.
    pub color_scheme: ColorScheme,
    /// How many times its initial size text is shown at.
    pub text_scale: MediaPreference<f32>,
    /// Whether motion is reduced.
    pub reduced_motion: MediaPreference<bool>,
}

impl Default for UIMediaPreferencesState {
    /// A fine pointer that hovers, a light scheme, text at its initial size
    /// and motion as authored, each following the reader's system setting.
    fn default() -> Self {
        Self {
            pointer: PointerPrecision::default(),
            hover: HoverKind::default(),
            color_scheme: ColorScheme::default(),
            text_scale: MediaPreference::following_system(1.0),
            reduced_motion: MediaPreference::following_system(false),
        }
    }
}

impl UIMediaPreferencesState {
    /// The engine state `preferences` holds.
    pub fn of(preferences: &UIMediaPreferences) -> &Self {
        &preferences.state
    }

    /// The engine state `preferences` holds, to change.
    pub fn of_mut(preferences: &mut UIMediaPreferences) -> &mut Self {
        &mut preferences.state
    }
}

/// One of the reader's preferences, in the layers it resolves through.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MediaPreference<T> {
    /// What a script set, which decides until it is reset.
    pub chosen: Option<T>,
    /// What the reader set for every app, where the platform reports it.
    pub system: Option<T>,
    /// Whether the project follows `system`.
    pub follow_system: bool,
    /// The project's default.
    pub default: T,
}

impl<T: Copy> MediaPreference<T> {
    /// A preference no script set, following the reader's system setting
    /// over `default`.
    pub fn following_system(default: T) -> Self {
        Self {
            chosen: None,
            system: None,
            follow_system: true,
            default,
        }
    }

    /// What a script set, else the system setting the project follows, else
    /// the project's default.
    pub fn value(&self) -> T {
        self.chosen
            .or(self.system.filter(|_| self.follow_system))
            .unwrap_or(self.default)
    }
}

/// The text scale `scale` sets, when it is a finite number above zero.
pub fn check_set_text_scale(_current: &UIMediaPreferences, scale: f32) -> Result<f32, UIMediaPreferencesError> {
    positive_finite(scale).ok_or(UIMediaPreferencesError::TextScaleOutOfRange)
}

/// Set the text scale a script chose, which [`check_set_text_scale`] passed.
pub fn apply_set_text_scale(target: &mut UIMediaPreferences, scale: f32) {
    target.state.text_scale.chosen = Some(scale);
}

/// Drop the text scale a script chose.
pub fn apply_reset_text_scale(target: &mut UIMediaPreferences) {
    target.state.text_scale.chosen = None;
}

/// Set whether a script chose reduced motion.
pub fn apply_set_reduced_motion(target: &mut UIMediaPreferences, reduced: bool) {
    target.state.reduced_motion.chosen = Some(reduced);
}

/// Drop the reduced motion a script chose.
pub fn apply_reset_reduced_motion(target: &mut UIMediaPreferences) {
    target.state.reduced_motion.chosen = None;
}

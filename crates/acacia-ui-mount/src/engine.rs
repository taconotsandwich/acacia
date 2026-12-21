//! Engine-internal DOM constructors and shell helpers excluded from `script`.

use std::time::Duration;

use acacia_core::Entity;
use acacia_ecs::{World, WorldAccess};
use acacia_ui_api::{DomRect, UICommandError};
use glam::Vec2;

use crate::UIDocumentStore;
use crate::dom::api::{Document, Element, PushDomOp};
use crate::dom::ops::{get_bounding_client_rect, show_modal, show_popover};
use crate::presentation::{presentation_number, set_presentation_number};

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
pub fn document_window(document: &Document<'_>) -> Option<u64> {
    document.with_instance(|_, state| state.target_window.0)
}

/// Whether `element` is shown after display/visibility/hidden resolution.
pub fn element_is_shown(element: &Element<'_, '_>) -> bool {
    element.is_shown_internal()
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
pub fn set_element_number(element: &Element<'_, '_>, value: f64) -> Result<bool, UICommandError> {
    let canvas = element.doc.canvas();
    let entity = element.entity;
    element.doc.mutate_or_defer(Ok(true), move |world| {
        UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
            set_presentation_number(world, state, entity, value)
        })
        .unwrap_or(Err(UICommandError::UnknownElement))
    })
}

/// Open a popover element anchored to `anchor`.
pub fn show_popover_at(element: &Element<'_, '_>, anchor: Option<Entity>) -> Result<bool, UICommandError> {
    let canvas = element.doc.canvas();
    let entity = element.entity;
    element
        .doc
        .mutate_or_defer(Ok(true), move |world| show_popover(world, canvas, entity, anchor))
}

/// Open a modal dialog element anchored to `anchor`.
pub fn show_modal_at(element: &Element<'_, '_>, anchor: Option<Entity>) -> Result<bool, UICommandError> {
    let canvas = element.doc.canvas();
    let entity = element.entity;
    element
        .doc
        .mutate_or_defer(Ok(true), move |world| show_modal(world, canvas, entity, anchor))
}

/// Ask the app's [`acacia_app::FrameDemand`] for a frame after `delay`.
pub fn request_frame_after(document: &Document<'_>, delay: Duration) {
    document.with_world(|world| {
        if let Some(demand) = world.get_resource::<acacia_app::FrameDemand>() {
            if delay.is_zero() {
                demand.request_frame();
            } else {
                demand.request_frame_after(delay);
            }
        }
    });
}

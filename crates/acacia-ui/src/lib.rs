#![forbid(unsafe_code)]

pub mod action_stream;
pub mod canvas;
pub mod canvas_serde;
pub mod canvas_state;
pub(crate) mod containers;
pub mod element_image;
pub mod extension;
pub mod geometry_cache;
pub mod mounted;
pub mod packages;
pub mod plugin;
pub mod popup;
pub mod presentation;
mod scene_assets;
pub mod script;
pub mod semantics;
pub mod snapshot;
pub mod systems;
pub mod text_renderer;
mod text_renderer_descriptor;
pub use text_renderer::TextRenderer;
pub use text_renderer_descriptor::register_text_renderer_descriptor;

pub use acacia_ui_api::UI_ABI_MAX_MESSAGE_BYTES;
pub use acacia_ui_api::{
    AbiType, UiActionBatch, UiActionCommand, UiActionCursor, UiActionCursorOverrun, UiActionEvent,
    UiActionId, UiActionModifiers, UiActionMount, UiActionPayload, UiActionPayloadData,
    UiActionReadError, UiActionReadErrorData, UiActionScroll, UiBindingId, UiCollectionFieldId,
    UiCollectionId, UiCommandError, UiDrawKind, UiElementId, UiElementRect, UiEventId, UiEventKey,
    UiEventPhase, UiFillRule, UiFocusDirection, UiHitTestResult, UiKeywordId, UiMessage,
    UiOptionElementId, UiOptionValue, UiPointerButton, UiPointerButtons, UiPointerFacts,
    UiPointerId, UiPointerType, UiPropertyId, UiPropertyValue, UiPropertyValueData,
    UiPropertyValueKind, UiScrollAlignment, UiSelectionMode, UiStateId, UiUnitScalar, UiValue,
    UiValueData,
};
pub use acacia_ui_core::{
    CascadingStyleSheets, CompiledBindingKind, CompiledUiDocument, CompiledUiDocumentLoader,
    CssLoader, DomNode, DomNodeKind, DomTree, PseudoState,
};
pub use acacia_ui_core::{animation, css_loader, dom, transition};
pub use acacia_ui_style::{
    HoverKind, MediaEnvironment, PointerKind, custom_state_id, custom_state_name,
    intern_custom_state, keyword_identity, longhand_id,
};
pub use action_stream::{
    UI_ACTION_FRAME_ARENA_BYTES, UI_RETAINED_ACTION_FRAMES, UiActionRecord, UiActionSource,
    UiActionStream,
};
pub use canvas::{
    CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UICanvasMount,
    UiCanvasMountRefusal, register_canvas_components, set_canvas_mount,
};
pub use canvas_serde::register_ui_canvas_descriptor;
pub use canvas_state::{UiDebugHighlight, UiDocumentAssets};
pub use element_image::{
    UiElementImage, UiElementImageRefusal, UiElementImages, set_element_image,
    ui_element_image_pump, ui_element_image_system,
};
pub use extension::{
    UiExtensionAttachments, UiExtensionElement, UiExtensionElements, UiExtensionFrame,
    UiExtensionRefusal, UiMountedExtension, UiMountedExtensions, ui_extension_system,
};
pub use mounted::{
    MountedDom, MountedNode, MountedSelection, MountedUiInstance, UiCollectionChange,
    UiCollectionRecord, UiDocumentStore, UiHandleRefusal, UiSelectionKey, UiStyleReservation,
    UiStyleSnapshot,
};
pub use packages::{UiPackageDescriptor, UiPackageRefusal, UiPackageRegistry};
pub use plugin::UiPlugin;
pub use popup::{
    OpenPopup, PlacedPopup, TooltipHover, UiPopupAnchor, UiPopupBehavior, UiPopupLayer, UiPopupTag,
    place_popup,
};
pub use presentation::{
    DRAW_ELEMENT, UiBindingValue, UiBindingWrite, UiDrawItem, action_id_for_node,
    apply_presentation_bindings, apply_presentation_collection_diff, clear_presentation_focus,
    clear_presentation_style, move_presentation_focus, presentation_binding, presentation_checked,
    presentation_collection, presentation_draw_list, presentation_element_rect,
    presentation_enabled, presentation_focus_within, presentation_hit_test, presentation_number,
    presentation_selected_index, presentation_selected_key, presentation_selected_keys,
    presentation_state, presentation_text, presentation_text_selection, presentation_tree_expanded,
    presentation_visible, replace_presentation_collection, replace_presentation_draw_list,
    set_presentation_binding, set_presentation_checked, set_presentation_class,
    set_presentation_enabled, set_presentation_number, set_presentation_selected_index,
    set_presentation_selected_key, set_presentation_selected_keys, set_presentation_state,
    set_presentation_style, set_presentation_text, set_presentation_text_ranges,
    set_presentation_text_selection, set_presentation_tree_expanded, set_presentation_visible,
    try_presentation_close_popup, try_presentation_collection_focus, try_presentation_focus,
    try_presentation_open_popup, try_presentation_replace_selection,
    try_presentation_scroll_into_view,
};
pub use semantics::{
    UiSemanticActions, UiSemanticNode, UiSemanticRole, UiSemanticState, UiSemanticTree,
    UiSemanticValue,
};
pub use systems::{
    UiFocusModality, UiFocusScopeFrame, UiFocusScopeKind, UiMediaPreferences, UiPointerCapture,
    canvas_position_from_window, hit_test_canvas_at, hit_test_canvas_from_window,
};

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

#[cfg(any(test, feature = "test-support"))]
#[path = "tests/work.rs"]
pub mod test_support;

pub use script::execute_presentation_message;

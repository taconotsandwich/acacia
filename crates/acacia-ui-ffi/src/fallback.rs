//! Optional thread-local fallback hook for threads that hold no ECS UI world
//! (such as the editor session thread forwarding DOM operations to the host
//! main thread).
//!
//! Runtime gameplay threads enter a `World` directly and never install a
//! fallback; this module contains no cross-thread channel, snapshot, or proxy
//! machinery of its own.

use std::cell::RefCell;
use std::rc::Rc;

use acacia_core::Entity;
use acacia_scripting_core::StatusCode;
use acacia_ui_api::{
    UIBindingId, UIBindingWrite, UICollectionChange, UICollectionId, UICollectionKey, UICollectionRecord,
    UIDocumentInstanceId, UIScrollAlignment, UITextRange, UIValue,
};
use acacia_ui_mount::UIDrawItem;

/// Fallback handler consulted by `acacia-ui-ffi` DOM exports only when no ECS
/// `World` is entered on the calling thread.
///
/// Every live-world-only method defaults to [`StatusCode::Unsupported`].
#[allow(unused_variables)]
pub trait UIDomFallback {
    fn is_mounted(&self, canvas: Entity) -> bool {
        false
    }

    fn document_instance(&self, canvas: Entity) -> Option<UIDocumentInstanceId> {
        None
    }

    fn root(&self, canvas: Entity) -> Option<Entity> {
        None
    }

    fn get_element(&self, canvas: Entity, element: Entity) -> bool {
        false
    }

    fn get_element_by_id(&self, canvas: Entity, id: &str) -> Option<Entity> {
        None
    }

    fn clear_focus(&self, canvas: Entity) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_text_content(&self, canvas: Entity, element: Entity, text: &str) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_attribute(&self, canvas: Entity, element: Entity, name: &str, value: &str) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn remove_attribute(&self, canvas: Entity, element: Entity, name: &str) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn class_set(&self, canvas: Entity, element: Entity, token: &str, enabled: bool) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn class_replace(
        &self,
        canvas: Entity,
        element: Entity,
        old_token: &str,
        new_token: &str,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn style_set_property(
        &self,
        canvas: Entity,
        element: Entity,
        property: &str,
        value: &str,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn style_remove_property(&self, canvas: Entity, element: Entity, property: &str) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_hidden(&self, canvas: Entity, element: Entity, value: bool) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_enabled(&self, canvas: Entity, element: Entity, value: bool) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_value(&self, canvas: Entity, element: Entity, value: &str) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_value_as_number(&self, canvas: Entity, element: Entity, value: Option<f64>) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_checked(&self, canvas: Entity, element: Entity, value: bool) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_read_only(&self, canvas: Entity, element: Entity, value: bool) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_input_mode(&self, canvas: Entity, element: Entity, value: &str) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_expanded(&self, canvas: Entity, element: Entity, value: bool) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_selected_index(&self, canvas: Entity, element: Entity, index: Option<i64>) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_selected_key(
        &self,
        canvas: Entity,
        element: Entity,
        key: Option<UICollectionKey>,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_selected_keys(
        &self,
        canvas: Entity,
        element: Entity,
        keys: Vec<UICollectionKey>,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_text_selection(&self, canvas: Entity, element: Entity, anchor: u32, focus: u32) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn replace_selection(&self, canvas: Entity, element: Entity, text: &str) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_text_ranges(&self, canvas: Entity, element: Entity, ranges: Vec<UITextRange>) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_tree_expanded(
        &self,
        canvas: Entity,
        element: Entity,
        key: UICollectionKey,
        expanded: bool,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_state(&self, canvas: Entity, element: Entity, name: &str, enabled: bool) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_scroll_offset(&self, canvas: Entity, element: Entity, offset: [f32; 2]) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn focus(&self, canvas: Entity, element: Entity) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn blur(&self, canvas: Entity, element: Entity) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn show_modal(&self, canvas: Entity, element: Entity) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn close(&self, canvas: Entity, element: Entity) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn show_popover(&self, canvas: Entity, element: Entity) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn toggle_popover(&self, canvas: Entity, element: Entity, force: Option<bool>) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn scroll_into_view(
        &self,
        canvas: Entity,
        element: Entity,
        block: UIScrollAlignment,
        inline: UIScrollAlignment,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_binding(&self, canvas: Entity, binding: UIBindingId, value: UIValue) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn apply_bindings(&self, canvas: Entity, writes: Vec<UIBindingWrite>) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn replace_collection(
        &self,
        canvas: Entity,
        collection: UICollectionId,
        records: Vec<UICollectionRecord>,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn apply_collection_diff(
        &self,
        canvas: Entity,
        collection: UICollectionId,
        changes: Vec<UICollectionChange>,
    ) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn replace_draw_list(&self, canvas: Entity, element: Entity, items: Vec<UIDrawItem>) -> Result<bool, StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_render_texture(&self, canvas: Entity, element: Entity, texture: Option<u64>) -> Result<(), StatusCode> {
        Err(StatusCode::Unsupported)
    }

    fn set_texture(&self, canvas: Entity, element: Entity, texture: Option<u64>) -> Result<(), StatusCode> {
        Err(StatusCode::Unsupported)
    }
}

thread_local! {
    static FALLBACK: RefCell<Option<Rc<dyn UIDomFallback>>> = const { RefCell::new(None) };
}

/// Keeps a [`UIDomFallback`] installed on the current thread until dropped,
/// restoring whatever fallback was previously bound.
pub struct UIDomFallbackGuard {
    previous: Option<Rc<dyn UIDomFallback>>,
}

impl Drop for UIDomFallbackGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        FALLBACK.with(|slot| *slot.borrow_mut() = previous);
    }
}

/// Bind `fallback` on the current thread for the lifetime of the returned guard.
pub fn bind_dom_fallback(fallback: Rc<dyn UIDomFallback>) -> UIDomFallbackGuard {
    let previous = FALLBACK.with(|slot| slot.replace(Some(fallback)));
    UIDomFallbackGuard { previous }
}

/// Invoke `f` with the fallback currently bound to this thread, if any.
pub(crate) fn with_dom_fallback<R>(f: impl FnOnce(&dyn UIDomFallback) -> R) -> Option<R> {
    let fallback = FALLBACK.with(|slot| slot.borrow().clone())?;
    Some(f(fallback.as_ref()))
}

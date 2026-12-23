//! Thin DOM API over ECS UI element entities: [`Document`], [`DomTokenList`],
//! and [`CssStyleDeclaration`].

use std::cell::RefCell;
use std::fmt::Display;

use acacia_core::Entity;
use acacia_ecs::{World, WorldAccess};
use acacia_ui_api::{
    UIBindingId, UIBindingWrite, UICollectionChange, UICollectionId, UICollectionKey, UICollectionRecord,
    UICommandError, UIDocumentInstanceId, UIFocusDirection, UIStateId, UIValue,
};

pub use super::element::Element;
use super::ops::{
    class_contains, class_replace, from_binding_value, to_binding_value, to_binding_write, to_collection_change,
    to_collection_record, to_selection_key, with_action_sink,
};
use super::refused::log_refused_write;
use super::style::{get_inline_style_property, remove_inline_style_property, set_inline_style_property};
use super::topology::{create_element, create_element_into, is_known_element};
use crate::presentation::{
    apply_presentation_bindings, apply_presentation_collection_diff, clear_presentation_focus, move_presentation_focus,
    presentation_binding, presentation_collection, replace_presentation_collection, set_presentation_binding,
    set_presentation_class, try_presentation_collection_focus,
};
use crate::systems::hit_test::hit_test_canvas_from_window;
use crate::{MountedUIInstance, UIDocumentStore};

/// A deferred DOM mutation queued when [`Document`] runs inside a Rust script
/// callback where only shared `&World` access is available.
pub type DeferredDomOp = Box<dyn FnOnce(&mut World) + Send + Sync>;

/// Host seam pushing a deferred DOM mutation and any pre-reserved entities.
pub type PushDomOp = fn(Vec<Entity>, DeferredDomOp);

pub(crate) enum DomBackend<'w> {
    Direct(RefCell<&'w mut World>),
    Deferred {
        world: WorldAccess<'w>,
        push: PushDomOp,
        reserved: RefCell<Vec<Entity>>,
    },
}

/// Thin DOM document view over one mounted [`crate::UICanvas`] entity.
pub struct Document<'w> {
    canvas: Entity,
    backend: DomBackend<'w>,
}

impl<'w> Document<'w> {
    pub(crate) fn from_world(world: &'w mut World, canvas: Entity) -> Self {
        Self {
            canvas,
            backend: DomBackend::Direct(RefCell::new(world)),
        }
    }

    pub(crate) fn from_deferred(world: WorldAccess<'w>, canvas: Entity, push: PushDomOp) -> Self {
        Self {
            canvas,
            backend: DomBackend::Deferred {
                world,
                push,
                reserved: RefCell::new(Vec::new()),
            },
        }
    }

    pub(crate) fn backend(&self) -> &DomBackend<'w> {
        &self.backend
    }

    pub(crate) fn with_world<R>(&self, f: impl FnOnce(&World) -> R) -> R {
        match &self.backend {
            DomBackend::Direct(world) => f(&world.borrow()),
            DomBackend::Deferred { world, .. } => f(world.world()),
        }
    }

    pub(crate) fn with_instance<R>(&self, f: impl FnOnce(&World, &MountedUIInstance) -> R) -> Option<R> {
        self.with_world(|world| {
            let store = world.get_resource::<UIDocumentStore>()?;
            let state = store.get(self.canvas)?;
            Some(f(world, state))
        })
    }

    /// Run `write` at once, or queue it when this document only reads the
    /// world, answering `queued`.
    ///
    /// Queueing refuses what no later state can answer: a canvas that mounts
    /// no document and an `element` that is not in it. Callers ask
    /// [`Self::check_queued`] about their own arguments first. What only shows
    /// when the queued write runs is logged, naming `operation`.
    pub(crate) fn write<R, E: Display + Into<UICommandError>>(
        &self,
        operation: &'static str,
        element: Option<Entity>,
        queued: R,
        write: impl FnOnce(&mut World) -> Result<R, E> + Send + Sync + 'static,
    ) -> Result<R, UICommandError> {
        match &self.backend {
            DomBackend::Direct(world) => write(&mut world.borrow_mut()).map_err(Into::into),
            DomBackend::Deferred { push, .. } => {
                self.check_target(element)?;
                let canvas = self.canvas;
                push(
                    Vec::new(),
                    Box::new(move |world| {
                        if let Err(error) = write(world) {
                            log_refused_write(world, operation, canvas, element, error);
                        }
                    }),
                );
                Ok(queued)
            }
        }
    }

    /// [`Self::write`] to the instance this canvas mounts.
    pub(crate) fn write_instance<R>(
        &self,
        operation: &'static str,
        element: Option<Entity>,
        queued: R,
        write: impl FnOnce(&mut World, &mut MountedUIInstance) -> Result<R, UICommandError> + Send + Sync + 'static,
    ) -> Result<R, UICommandError> {
        let canvas = self.canvas;
        self.write(operation, element, queued, move |world| {
            UIDocumentStore::with_instance_mut(world, canvas, write).unwrap_or(Err(UICommandError::UnknownElement))
        })
    }

    /// Ask `check` about a write to `element` this document will queue, while
    /// its caller can still be told. A write that runs at once answers for
    /// itself.
    pub(crate) fn check_queued(
        &self,
        element: Option<Entity>,
        check: impl FnOnce(&World, &MountedUIInstance) -> Result<(), UICommandError>,
    ) -> Result<(), UICommandError> {
        if let DomBackend::Direct(_) = &self.backend {
            return Ok(());
        }
        self.check_target(element)?;
        self.with_instance(check).unwrap_or(Err(UICommandError::UnknownElement))
    }

    /// Whether this canvas mounts a document, and `element` is in it or is one
    /// this document has queued the creation of.
    pub(crate) fn check_target(&self, element: Option<Entity>) -> Result<(), UICommandError> {
        let queued = |element| match &self.backend {
            DomBackend::Direct(_) => false,
            DomBackend::Deferred { reserved, .. } => reserved.borrow().contains(&element),
        };
        self.with_instance(|world, state| match element {
            Some(element) if !queued(element) => state.resolve(world, element).map(drop).map_err(Into::into),
            _ => Ok(()),
        })
        .unwrap_or(Err(UICommandError::UnknownElement))
    }

    /// Canvas entity this document addresses.
    pub const fn canvas(&self) -> Entity {
        self.canvas
    }

    /// Whether this canvas currently has a mounted UI document.
    pub fn is_mounted(&self) -> bool {
        self.with_instance(|_, _| true).unwrap_or(false)
    }

    /// Identity of the mounted document instance, when mounted.
    pub fn document_instance(&self) -> Option<UIDocumentInstanceId> {
        self.with_instance(|_, state| state.document_instance())
    }

    /// Root element of the mounted document, when mounted.
    pub fn root(&self) -> Option<Element<'_, 'w>> {
        let entity = self.with_instance(|_, state| state.root())?;
        Some(Element { doc: self, entity })
    }

    /// Currently focused element on this document (or inside a canvas mounted
    /// within it), if any.
    pub fn active_element(&self) -> Option<Element<'_, 'w>> {
        let entity = self.with_world(|world| {
            let store = world.get_resource::<UIDocumentStore>()?;
            if let Some(focused) = store.get(self.canvas).and_then(|state| state.focused_node) {
                return Some(focused);
            }
            crate::presentation::focus_paths(world, &store)
                .into_iter()
                .find(|path| path.contains_canvas(self.canvas))
                .map(|path| path.focused)
        })?;
        Some(Element { doc: self, entity })
    }

    /// Wrap a live element entity belonging to this document.
    pub fn get_element(&self, entity: Entity) -> Option<Element<'_, 'w>> {
        self.with_instance(|world, state| state.resolve(world, entity).ok())
            .flatten()
            .map(|entity| Element { doc: self, entity })
    }

    /// First live element matching CSS selector `selector`.
    pub fn query_selector(&self, selector: &str) -> Option<Element<'_, 'w>> {
        let entity = self
            .with_instance(|world, state| state.query_selector_in(world, state.root(), selector))
            .flatten()?;
        Some(Element { doc: self, entity })
    }

    /// All live elements matching CSS selector `selector` in document order.
    pub fn query_selector_all(&self, selector: &str) -> Vec<Element<'_, 'w>> {
        let entities = self
            .with_instance(|world, state| state.query_selector_all_in(world, state.root(), selector))
            .flatten()
            .unwrap_or_default();
        entities
            .into_iter()
            .map(|entity| Element { doc: self, entity })
            .collect()
    }

    /// Element matching `id` (`acacia-id` or HTML `id`).
    pub fn get_element_by_id(&self, id: &str) -> Option<Element<'_, 'w>> {
        let entity = self
            .with_instance(|world, state| state.get_element_by_id(world, id))
            .flatten()?;
        Some(Element { doc: self, entity })
    }

    /// Topmost live element at logical window coordinates `(x, y)`.
    pub fn element_from_point(&self, x: f32, y: f32) -> Option<Element<'_, 'w>> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let entity = self
            .with_instance(|world, state| hit_test_canvas_from_window(world, state, [x, y]))
            .flatten()?;
        Some(Element { doc: self, entity })
    }

    /// Create a detached UI element of tag `tag_name` owned by this document.
    pub fn create_element(&self, tag_name: &str) -> Result<Element<'_, 'w>, UICommandError> {
        let canvas = self.canvas;
        let tag = tag_name.to_owned();
        match &self.backend {
            DomBackend::Direct(world) => {
                let entity = create_element(&mut world.borrow_mut(), canvas, &tag)?;
                Ok(Element { doc: self, entity })
            }
            DomBackend::Deferred { world, push, reserved } => {
                if !self.is_mounted() {
                    return Err(UICommandError::UnknownElement);
                }
                if !is_known_element(world.world(), &tag) {
                    return Err(UICommandError::TopologyMutation);
                }
                let entity = world.reserve_entity();
                reserved.borrow_mut().push(entity);
                push(
                    vec![entity],
                    Box::new(move |world| {
                        if let Err(error) = create_element_into(world, canvas, entity, &tag) {
                            log_refused_write(world, "create_element", canvas, None, error);
                        }
                    }),
                );
                Ok(Element { doc: self, entity })
            }
        }
    }

    /// Intern a CSS custom state name for `:state(...)` matching.
    pub fn resolve_state(&self, name: &str) -> Option<UIStateId> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }
        Some(acacia_ui_style::intern_custom_state(trimmed))
    }

    /// Read the last committed value of binding slot `binding`.
    pub fn get_binding(&self, binding: UIBindingId) -> Result<Option<UIValue>, UICommandError> {
        self.with_instance(|_, state| {
            presentation_binding(state, binding).map(|value| value.map(|v| from_binding_value(&v)))
        })
        .unwrap_or(Err(UICommandError::UnknownElement))
    }

    /// Write `value` into binding slot `binding`.
    pub fn set_binding(&self, binding: UIBindingId, value: UIValue) -> Result<bool, UICommandError> {
        let converted = to_binding_value(&value)?;
        self.check_queued(None, |_, state| {
            state.declarations.check_binding(binding, &converted).map(drop)
        })?;
        self.write_instance("set_binding", None, true, move |world, state| {
            set_presentation_binding(world, state, binding, converted)
        })
    }

    /// Apply a transactional batch of binding writes.
    pub fn apply_bindings(&self, updates: &[UIBindingWrite]) -> Result<bool, UICommandError> {
        let converted: Vec<_> = updates.iter().map(to_binding_write).collect::<Result<Vec<_>, _>>()?;
        self.check_queued(None, |_, state| {
            converted
                .iter()
                .try_for_each(|write| state.declarations.check_binding(write.binding, &write.value).map(drop))
        })?;
        self.write_instance("apply_bindings", None, true, move |world, state| {
            apply_presentation_bindings(world, state, &converted)
        })
    }

    /// Number of records currently stored in `collection`.
    pub fn get_collection_count(&self, collection: UICollectionId) -> Result<usize, UICommandError> {
        self.with_instance(|_, state| presentation_collection(state, collection).map(|records| records.len()))
            .unwrap_or(Err(UICommandError::UnknownElement))
    }

    /// Replace all records in `collection`.
    pub fn replace_collection(
        &self,
        collection: UICollectionId,
        records: &[UICollectionRecord],
    ) -> Result<bool, UICommandError> {
        let converted: Vec<_> = records
            .iter()
            .map(to_collection_record)
            .collect::<Result<Vec<_>, _>>()?;
        self.check_queued(None, |_, state| {
            state.declarations.check_collection_records(collection, &converted)
        })?;
        self.write_instance("replace_collection", None, true, move |world, state| {
            replace_presentation_collection(world, state, collection, converted)
        })
    }

    /// Apply incremental collection changes to `collection`.
    pub fn apply_collection_diff(
        &self,
        collection: UICollectionId,
        changes: &[UICollectionChange],
    ) -> Result<bool, UICommandError> {
        let converted: Vec<_> = changes
            .iter()
            .map(to_collection_change)
            .collect::<Result<Vec<_>, _>>()?;
        self.check_queued(None, |_, state| {
            state.declarations.check_collection_changes(collection, &converted)
        })?;
        self.write_instance("apply_collection_diff", None, true, move |world, state| {
            apply_presentation_collection_diff(world, state, collection, &converted)
        })
    }

    /// Find an element with `local_id` inside the materialized row `key` of
    /// collection view `view`.
    pub fn find_collection_item(
        &self,
        view: &Element<'_, 'w>,
        key: &UICollectionKey,
        local_id: &str,
    ) -> Option<Element<'_, 'w>> {
        let sel_key = to_selection_key(key);
        let entity = self
            .with_instance(|world, state| state.collection_item_handle(world, view.entity, &sel_key, local_id))
            .flatten()?;
        Some(Element { doc: self, entity })
    }

    /// Scroll and focus the element `local_id` in row `key` of collection view
    /// `view`, materializing it if virtualized.
    pub fn focus_collection_item(
        &self,
        view: &Element<'_, 'w>,
        key: &UICollectionKey,
        local_id: &str,
    ) -> Result<Element<'_, 'w>, UICommandError> {
        let canvas = self.canvas;
        let view_entity = view.entity;
        let sel_key = to_selection_key(key);
        let local_id = local_id.to_owned();
        let queued = Entity::PLACEHOLDER;
        let entity = self.write_instance(
            "focus_collection_item",
            Some(view_entity),
            queued,
            move |world, state| {
                with_action_sink(world, |world, stream| {
                    try_presentation_collection_focus(world, state, stream, canvas, view_entity, &sel_key, &local_id)
                })
            },
        )?;
        Ok(Element { doc: self, entity })
    }

    /// Clear focus on this document's canvas.
    pub fn clear_focus(&self) -> Result<bool, UICommandError> {
        let canvas = self.canvas;
        self.write_instance("clear_focus", None, true, move |world, state| {
            Ok(with_action_sink(world, |world, stream| {
                clear_presentation_focus(world, state, stream, canvas)
            }))
        })
    }

    /// Move focus in `direction` on this document's canvas.
    pub fn move_focus(&self, direction: UIFocusDirection) -> Option<Element<'_, 'w>> {
        let canvas = self.canvas;
        let moved = self.write_instance("move_focus", None, None, move |world, state| {
            Ok(with_action_sink(world, |world, stream| {
                move_presentation_focus(world, state, stream, canvas, direction)
            }))
        });
        let entity = moved.ok().flatten()?;
        Some(Element { doc: self, entity })
    }
}

/// Live CSS class token list of a DOM [`Element`].
#[derive(Clone, Copy)]
pub struct DomTokenList<'a, 'w> {
    element: Element<'a, 'w>,
}

impl<'a, 'w> DomTokenList<'a, 'w> {
    pub(crate) const fn new(element: Element<'a, 'w>) -> Self {
        Self { element }
    }

    /// Add CSS class `token` if absent.
    pub fn add(&self, token: &str) -> Result<bool, UICommandError> {
        self.set(token, true)
    }

    /// Remove CSS class `token` if present.
    pub fn remove(&self, token: &str) -> Result<bool, UICommandError> {
        self.set(token, false)
    }

    /// Toggle CSS class `token` (optionally forced to `force`), returning
    /// whether the class is present afterward.
    pub fn toggle(&self, token: &str, force: Option<bool>) -> Result<bool, UICommandError> {
        let next = force.unwrap_or_else(|| !self.contains(token));
        let _ = self.set(token, next)?;
        Ok(next)
    }

    /// Whether CSS class `token` is present on this element.
    pub fn contains(&self, token: &str) -> bool {
        self.element
            .doc
            .with_instance(|world, state| class_contains(world, state, self.element.entity, token).unwrap_or(false))
            .unwrap_or(false)
    }

    /// Replace `old_token` with `new_token` when `old_token` is present.
    pub fn replace(&self, old_token: &str, new_token: &str) -> Result<bool, UICommandError> {
        let old_token = old_token.to_owned();
        let new_token = new_token.to_owned();
        self.element.write("class_list.replace", move |world, state, entity| {
            class_replace(world, state, entity, &old_token, &new_token)
        })
    }

    fn set(&self, token: &str, enabled: bool) -> Result<bool, UICommandError> {
        let operation = if enabled { "class_list.add" } else { "class_list.remove" };
        let token = token.to_owned();
        self.element.write(operation, move |world, state, entity| {
            set_presentation_class(world, state, entity, &token, enabled)
        })
    }
}

/// Live inline CSS declaration block of a DOM [`Element`].
#[derive(Clone, Copy)]
pub struct CssStyleDeclaration<'a, 'w> {
    element: Element<'a, 'w>,
}

impl<'a, 'w> CssStyleDeclaration<'a, 'w> {
    pub(crate) const fn new(element: Element<'a, 'w>) -> Self {
        Self { element }
    }

    /// Read inline CSS property `property`, or `""` when absent.
    pub fn get_property_value(&self, property: &str) -> String {
        self.element
            .doc
            .with_instance(|world, state| {
                get_inline_style_property(world, state, self.element.entity, property).unwrap_or_default()
            })
            .unwrap_or_default()
    }

    /// Set inline CSS property `property` to `value` (empty removes it).
    pub fn set_property(&self, property: &str, value: &str) -> Result<bool, UICommandError> {
        let property = property.to_owned();
        let value = value.to_owned();
        self.element.write("style.set_property", move |world, state, entity| {
            set_inline_style_property(world, state, entity, &property, &value)
        })
    }

    /// Remove inline CSS property `property` and return its previous value.
    pub fn remove_property(&self, property: &str) -> Result<String, UICommandError> {
        let previous = self.get_property_value(property);
        let entity = self.element.entity;
        let property = property.to_owned();
        self.element
            .doc
            .write_instance("style.remove_property", Some(entity), previous, move |world, state| {
                remove_inline_style_property(world, state, entity, &property)
            })
    }
}

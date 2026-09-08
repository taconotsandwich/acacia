//! Which elements each extension owns, decided once per mount.
//!
//! The document's node table is fixed for the life of a mount, so the tags an
//! extension claims are matched exactly once, when the canvas mounts, and the
//! resulting rows stand until that mount ends. A remount is a different mount:
//! its rows are rebuilt with fresh handles, and the previous mount's rows
//! depart. Nothing here is rescanned per frame.

use std::collections::BTreeMap;

use acacia_core::Entity;
use acacia_ecs::Resource;
use acacia_ui_api::UiElementId;

use crate::mounted::UiDocumentStore;

use super::UiMountedExtensions;

/// One element an extension owns.
///
/// The handle is what every read and write goes through: it names the element
/// on the mount that issued it and nothing else. `node` is a fact about that
/// mount, carried so an extension can report an element in the document's own
/// terms (which is what a `dom_index` in an engine event is); it is never a
/// write key, so it cannot outlive the handle beside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiExtensionElement {
    /// The canvas whose mounted document holds this element.
    pub canvas: Entity,
    /// The handle this mount issued for it.
    pub element: UiElementId,
    /// Its index in the mounted document's node table.
    pub node: u32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct AttachedRow {
    pub(super) extension: usize,
    pub(super) element: UiExtensionElement,
}

struct CanvasAttachments {
    root: UiElementId,
    rows: Vec<AttachedRow>,
}

/// Every extension element live in this world.
#[derive(Default)]
pub struct UiExtensionAttachments {
    canvases: BTreeMap<Entity, CanvasAttachments>,
}

impl Resource for UiExtensionAttachments {}

impl UiExtensionAttachments {
    /// A world with nothing attached.
    pub fn new() -> Self {
        Self::default()
    }

    /// How many elements are attached across every canvas.
    pub fn len(&self) -> usize {
        self.canvases
            .values()
            .map(|attached| attached.rows.len())
            .sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The live elements of the extension registered at `extension`.
    pub(super) fn elements_of(
        &self,
        extension: usize,
    ) -> impl Iterator<Item = UiExtensionElement> + use<'_> {
        self.canvases
            .values()
            .flat_map(|attached| attached.rows.iter())
            .filter(move |row| row.extension == extension)
            .map(|row| row.element)
    }

    /// Bring the table level with the store, reporting what left and what
    /// arrived.
    ///
    /// A canvas that unmounted, and a canvas whose document was replaced, both
    /// retire every row they had: the handles those rows carry stopped naming
    /// anything the moment the mount they belong to ended.
    pub(super) fn reconcile(
        &mut self,
        store: &UiDocumentStore,
        extensions: &UiMountedExtensions,
        departed: &mut Vec<AttachedRow>,
        arrived: &mut Vec<AttachedRow>,
    ) {
        departed.clear();
        arrived.clear();
        self.canvases.retain(|entity, attached| {
            let still_mounted = store
                .get(*entity)
                .is_some_and(|instance| instance.identify(instance.root()) == attached.root);
            if !still_mounted {
                departed.extend(attached.rows.iter().copied());
            }
            still_mounted
        });

        for (&entity, instance) in store.iter() {
            if self.canvases.contains_key(&entity) {
                continue;
            }
            let mut rows = Vec::new();
            for node in 0..instance.node_count() as u32 {
                let authored = &instance.dom().nodes[node as usize];
                if !authored.is_element() {
                    continue;
                }
                let Some(extension) = extensions.iter().position(|extension| {
                    extension
                        .elements()
                        .iter()
                        .any(|claimed| *claimed == authored.tag)
                }) else {
                    continue;
                };
                rows.push(AttachedRow {
                    extension,
                    element: UiExtensionElement {
                        canvas: entity,
                        element: instance.identify(node),
                        node,
                    },
                });
            }
            arrived.extend(rows.iter().copied());
            self.canvases.insert(
                entity,
                CanvasAttachments {
                    root: instance.identify(instance.root()),
                    rows,
                },
            );
        }
    }
}

//! Which elements each extension owns, decided once per mount.

use std::collections::BTreeMap;

use acacia_core::Entity;
use acacia_ecs::{Resource, World};
use acacia_ui_api::UIElementId;

use crate::ecs_dom::UIWorldViews;
use crate::mounted::UIDocumentStore;

use super::UIMountedExtensions;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIExtensionElement {
    pub canvas: Entity,
    pub element: UIElementId,
    pub node: Entity,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct AttachedRow {
    pub extension: usize,
    pub element: UIExtensionElement,
}

struct CanvasAttachments {
    root: UIElementId,
    rows: Vec<AttachedRow>,
}

#[derive(Default)]
pub struct UIExtensionAttachments {
    canvases: BTreeMap<Entity, CanvasAttachments>,
}

impl Resource for UIExtensionAttachments {}

impl UIExtensionAttachments {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.canvases.values().map(|attached| attached.rows.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(super) fn elements_of(&self, extension: usize) -> impl Iterator<Item = UIExtensionElement> + use<'_> {
        self.canvases
            .values()
            .flat_map(|attached| attached.rows.iter())
            .filter(move |row| row.extension == extension)
            .map(|row| row.element)
    }

    pub(super) fn reconcile(
        &mut self,
        world: &World,
        store: &UIDocumentStore,
        extensions: &UIMountedExtensions,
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

        let views = UIWorldViews::new(world);
        for (&entity, instance) in store.iter() {
            if self.canvases.contains_key(&entity) {
                continue;
            }
            let tree = views.tree(instance);
            let mut rows = Vec::new();
            for node in tree.pre_order() {
                let Some(el) = tree.element(node) else {
                    continue;
                };
                let Some(extension) = extensions
                    .iter()
                    .position(|extension| extension.elements().iter().any(|claimed| *claimed == el.tag))
                else {
                    continue;
                };
                rows.push(AttachedRow {
                    extension,
                    element: UIExtensionElement {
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

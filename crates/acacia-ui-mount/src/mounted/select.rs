//! Selector cache and live CSS selector queries over ECS element entities.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_style::CanonicalSelector;

use super::MountedUIInstance;
use crate::ecs_dom::UIWorldViews;

/// How many selector sources one instance keeps parsed.
pub(crate) const SELECTOR_CACHE_CAPACITY: usize = 256;

type Parsed = Option<Arc<[CanonicalSelector]>>;

/// The selector lists one instance has parsed, keyed by their source.
#[derive(Default)]
pub struct SelectorCache {
    parsed: Mutex<HashMap<Box<str>, Parsed>>,
}

impl SelectorCache {
    /// The selector list `source` spells, or `None` when it spells none.
    pub fn parse(&self, source: &str) -> Parsed {
        let mut parsed = self.parsed.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(selectors) = parsed.get(source) {
            return selectors.clone();
        }
        if parsed.len() >= SELECTOR_CACHE_CAPACITY {
            parsed.clear();
        }
        let selectors = acacia_ui_style::parse_selector_list(source).ok().map(Arc::from);
        parsed.insert(source.into(), selectors.clone());
        selectors
    }
}

impl MountedUIInstance {
    /// The first element `source` matches among the entities local to `origin`:
    /// the collection item `origin` was projected into, or the authored
    /// document.
    pub(crate) fn find_local_selector(&self, world: &World, origin: Entity, source: &str) -> Option<Entity> {
        let selectors = self.selectors.parse(source)?;
        let views = UIWorldViews::new(world);
        let tree = views.tree(self);
        let (scope, candidates): (Entity, &[Entity]) = match self.projected_item(origin) {
            Some((view, item)) => {
                let item = &self.collections.projection(view)?.mounted[item].1;
                (item.root, &item.nodes)
            }
            None => (self.root, &self.authored_nodes),
        };
        candidates.iter().copied().find(|&node| {
            tree.is_element(node) && selectors.iter().any(|selector| selector.matches_in(&tree, node, scope))
        })
    }

    /// Every authored element `source` matches, in document order, or `None`
    /// when `source` is not a selector list.
    pub fn find_all_selector(&self, world: &World, source: &str) -> Option<Vec<Entity>> {
        let selectors = self.selectors.parse(source)?;
        let views = UIWorldViews::new(world);
        let tree = views.tree(self);
        let scope = self.root;
        Some(
            self.authored_nodes
                .iter()
                .copied()
                .filter(|&node| {
                    tree.is_element(node) && selectors.iter().any(|selector| selector.matches_in(&tree, node, scope))
                })
                .collect(),
        )
    }

    /// First live element matching `source` within `scope` (excluding `scope`
    /// itself when `scope != self.root`, matching DOM `Element.querySelector`),
    /// or `None` when `source` is invalid or matches nothing.
    pub fn query_selector_in(&self, world: &World, scope: Entity, source: &str) -> Option<Entity> {
        let selectors = self.selectors.parse(source)?;
        let views = UIWorldViews::new(world);
        let tree = views.tree(self);
        let skip_scope = scope != self.root;
        tree.subtree_pre_order(scope).into_iter().find(|&node| {
            (!skip_scope || node != scope)
                && tree.is_element(node)
                && selectors.iter().any(|selector| selector.matches_in(&tree, node, scope))
        })
    }

    /// Every live element matching `source` within `scope` in document order,
    /// or `None` when `source` is not a valid selector list.
    pub fn query_selector_all_in(&self, world: &World, scope: Entity, source: &str) -> Option<Vec<Entity>> {
        let selectors = self.selectors.parse(source)?;
        let views = UIWorldViews::new(world);
        let tree = views.tree(self);
        let skip_scope = scope != self.root;
        Some(
            tree.subtree_pre_order(scope)
                .filter(|&node| {
                    (!skip_scope || node != scope)
                        && tree.is_element(node)
                        && selectors.iter().any(|selector| selector.matches_in(&tree, node, scope))
                })
                .collect(),
        )
    }
}

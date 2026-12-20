//! What the selector engine and the cascade see of a mounted document.
//!
//! Matching runs against the instance, not against the authored tree: a class
//! toggled at runtime, a control that was checked, a value that was typed, a
//! custom state a surface set and the pseudo state the input pass recomputed
//! all decide which rules apply.
//! Structure and authored identity come from the shared document underneath.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use acacia_text::Direction;
use acacia_text::direction::first_strong_direction;
use acacia_ui_api::UIStateId;
use acacia_ui_style::selector::participates_in_auto_directionality;
use acacia_ui_style::{CanonicalSelector, Declaration, DomAccess, PseudoState};

use super::{MountedDom, MountedUIInstance};

/// How many selector sources one instance keeps parsed.
pub(crate) const SELECTOR_CACHE_CAPACITY: usize = 256;

/// What one source parsed to: its selector list, or nothing when it is not
/// one.
type Parsed = Option<Arc<[CanonicalSelector]>>;

/// The selector lists one instance has parsed, keyed by their source.
///
/// A script that asks the same query every frame reads the parsed list back
/// instead of parsing it again, and a source that does not parse is
/// remembered as not parsing. A full cache starts over, so selectors a script
/// builds at runtime cannot grow it without bound. Parsing does not depend on
/// the document, so nothing the document does invalidates an entry.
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
    /// The first element `source` matches among the nodes local to `origin`:
    /// the record `origin` was projected into, or the authored document.
    pub(crate) fn find_local_selector(&self, origin: u32, source: &str) -> Option<u32> {
        let selectors = self.selectors.parse(source)?;
        let (scope, range) = match self.projected_item(origin) {
            Some((view, item)) => {
                let item = &self.collections.projection(view)?.mounted[item].1;
                (item.root, item.root..item.root + item.length)
            }
            None => self.authored_scope(),
        };
        self.matching(&selectors, scope, range).next()
    }

    /// Every authored element `source` matches, in document order, or `None`
    /// when `source` is not a selector list.
    pub fn find_all_selector(&self, source: &str) -> Option<Vec<u32>> {
        let selectors = self.selectors.parse(source)?;
        let (scope, range) = self.authored_scope();
        Some(self.matching(&selectors, scope, range).collect())
    }

    /// The authored document: its root is what `:scope` names.
    fn authored_scope(&self) -> (u32, Range<u32>) {
        (self.dom.root, 0..self.authored_children.len() as u32)
    }

    fn matching<'a>(
        &'a self,
        selectors: &'a [CanonicalSelector],
        scope: u32,
        range: Range<u32>,
    ) -> impl Iterator<Item = u32> + 'a {
        let view = self.view();
        range.filter(move |&node| {
            self.dom.nodes[node as usize].is_element()
                && selectors.iter().any(|selector| selector.matches_in(&view, node, scope))
        })
    }
}

impl<'a> MountedDom<'a> {
    /// `idx`'s element children as selectors count them: every one but the
    /// internal hint popovers `title` adds, default `<summary>` nodes and an
    /// input picker's popup, which no author wrote.
    fn authored_element_children(self, idx: u32) -> impl Iterator<Item = u32> + 'a {
        let nodes = self.nodes;
        let in_picker = nodes[idx as usize].in_picker;
        self.dom.element_children(idx).filter(move |&child| {
            nodes[child as usize].tooltip_owner.is_none()
                && nodes[child as usize].default_summary_owner.is_none()
                && (in_picker || !nodes[child as usize].in_picker)
        })
    }

    /// The direction the first strong character of the text inside `idx`
    /// gives, in tree order: the run `idx` holds, then its children's that
    /// [`Self::text_counts_around`] keeps.
    fn first_strong_within(self, idx: u32) -> Option<Direction> {
        self.text(idx).and_then(first_strong_direction).or_else(|| {
            self.dom.nodes[idx as usize]
                .children
                .iter()
                .copied()
                .filter(|&child| self.text_counts_around(child))
                .find_map(|child| self.first_strong_within(child))
        })
    }

    /// Whether the text inside `node` counts toward the automatic direction
    /// of the element around it. A text node's does. An element's does unless
    /// it is one of the internal nodes no author wrote, a text field, whose
    /// value is not text inside it, or an element
    /// [`participates_in_auto_directionality`] leaves out.
    pub(crate) fn text_counts_around(self, node: u32) -> bool {
        let state = &self.nodes[node as usize];
        self.dom.nodes[node as usize].is_text()
            || (state.tooltip_owner.is_none()
                && state.default_summary_owner.is_none()
                && !state.in_picker
                && !crate::systems::controls::is_text_input(self, node)
                && participates_in_auto_directionality(&self, node))
    }
}

impl DomAccess for MountedDom<'_> {
    fn tag(&self, idx: u32) -> &str {
        &self.dom.nodes[idx as usize].tag
    }

    fn id(&self, idx: u32) -> Option<&str> {
        self.dom.nodes[idx as usize].id.as_deref()
    }

    fn classes(&self, idx: u32) -> &[String] {
        MountedDom::classes(*self, idx)
    }

    fn pseudo_state(&self, idx: u32) -> PseudoState {
        self.nodes[idx as usize].pseudo_state
    }

    fn parent_idx(&self, idx: u32) -> Option<u32> {
        self.dom.nodes[idx as usize].parent
    }

    fn child_count(&self, idx: u32) -> usize {
        self.authored_element_children(idx).count()
    }

    fn child_at(&self, idx: u32, position: usize) -> Option<u32> {
        self.authored_element_children(idx).nth(position)
    }

    fn has_content(&self, idx: u32) -> bool {
        let has_own_runtime_text = !self.dom.nodes[idx as usize].is_text()
            && self.nodes[idx as usize]
                .text
                .as_deref()
                .is_some_and(|text| !text.is_empty());
        has_own_runtime_text
            || self.dom.nodes[idx as usize].children.iter().any(|child| {
                (self.dom.nodes[*child as usize].is_element()
                    && self.nodes[*child as usize].tooltip_owner.is_none()
                    && self.nodes[*child as usize].default_summary_owner.is_none()
                    && !self.nodes[*child as usize].in_picker)
                    || MountedDom::text(*self, *child).is_some_and(|text| !text.is_empty())
            })
    }

    fn attribute(&self, idx: u32, name: &str) -> Option<&str> {
        MountedDom::value(*self, idx, name)
    }

    fn authored_attribute(&self, idx: u32, name: &str) -> Option<&str> {
        self.dom.nodes[idx as usize].attribute(name)
    }

    fn inline_declarations(&self, idx: u32) -> &[Declaration] {
        self.nodes[idx as usize]
            .inline_style
            .as_deref()
            .unwrap_or(&self.dom.nodes[idx as usize].inline_style)
    }

    fn is_checked(&self, idx: u32) -> bool {
        MountedDom::is_checked(*self, idx)
    }

    fn is_disabled(&self, idx: u32) -> bool {
        acacia_ui_style::selector::is_control_disabled(self, idx, |dom, node| MountedDom::is_disabled(*dom, node))
    }

    fn is_enabled(&self, idx: u32) -> bool {
        acacia_ui_style::selector::is_control_enabled(self, idx)
    }

    fn is_read_write(&self, idx: u32) -> bool {
        let has_slot = self.dom.element_children(idx).next().is_none() && self.dom.direct_text_nodes(idx).count() <= 1;
        acacia_ui_style::selector::is_control_read_write(self, idx, has_slot)
    }

    fn is_in_range(&self, idx: u32) -> bool {
        let raw = self.direct_text_content(idx);
        acacia_ui_style::selector::control_range_status(
            self.tag(idx),
            self.attribute(idx, "type"),
            self.attribute(idx, "min"),
            self.attribute(idx, "max"),
            raw.as_deref(),
        ) == Some(true)
    }

    fn is_out_of_range(&self, idx: u32) -> bool {
        let raw = self.direct_text_content(idx);
        acacia_ui_style::selector::control_range_status(
            self.tag(idx),
            self.attribute(idx, "type"),
            self.attribute(idx, "min"),
            self.attribute(idx, "max"),
            raw.as_deref(),
        ) == Some(false)
    }

    fn is_default(&self, idx: u32) -> bool {
        acacia_ui_style::selector::is_default_control(self, idx)
    }

    fn is_open(&self, idx: u32) -> bool {
        match self.tag(idx) {
            "details" => acacia_ui_style::selector::has_open_attribute(self, idx),
            "dialog" => self.is_open_popup(idx) || acacia_ui_style::selector::has_open_attribute(self, idx),
            "select" => crate::systems::controls::select::is_open(*self, idx),
            _ => false,
        }
    }

    fn is_popover_open(&self, idx: u32) -> bool {
        self.value(idx, "popover").is_some() && self.is_open_popup(idx)
    }

    fn is_modal(&self, idx: u32) -> bool {
        self.tag(idx) == "dialog" && self.popups.entry(idx).is_some_and(|open| open.behavior.modal)
    }

    fn select_picker_owner(&self, idx: u32) -> Option<u32> {
        crate::systems::controls::select::popup_owner(*self, idx)
    }

    fn has_custom_state(&self, idx: u32, state: UIStateId) -> bool {
        MountedDom::has_custom_state(*self, idx, state)
    }

    fn is_indeterminate(&self, idx: u32) -> bool {
        MountedDom::is_indeterminate(*self, idx)
    }

    fn is_placeholder_shown(&self, idx: u32) -> bool {
        // The hint is derived per frame from the field's own state, so it is
        // asked for here rather than stored: what it is derived from -- the
        // committed text and the preedit -- is what the view already carries.
        crate::systems::controls::placeholder_display_text(*self, idx).is_some()
    }

    fn computed_display(&self, idx: u32) -> Option<acacia_ui_style::Display> {
        Some(self.style(idx).display)
    }

    fn auto_directionality(&self, idx: u32) -> Option<Direction> {
        if crate::systems::controls::is_text_input(*self, idx) {
            return self
                .direct_text_content(idx)
                .as_deref()
                .and_then(first_strong_direction);
        }
        self.first_strong_within(idx)
    }
}

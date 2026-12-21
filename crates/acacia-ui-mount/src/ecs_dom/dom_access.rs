use acacia_core::Entity;
use acacia_text::Direction;
use acacia_text::direction::first_strong_direction;
use acacia_ui_api::UIStateId;
use acacia_ui_style::selector::participates_in_auto_directionality;
use acacia_ui_style::{Declaration, DomAccess, PseudoState};

use super::UITreeView;

impl<'a> UITreeView<'a, '_> {
    /// Whether `child` under `parent` is visible to CSS selectors (excluding
    /// text nodes, internal `title` tooltips, default `<summary>` nodes, and
    /// the input picker popup).
    #[inline]
    fn is_authored_element(self, parent_in_picker: bool, child: Entity) -> bool {
        let Some(el) = self.elements.get(child) else {
            return false;
        };
        el.tooltip_owner.is_none() && el.default_summary_owner.is_none() && (parent_in_picker || !el.in_picker)
    }

    /// Element children of `entity` visible to CSS selectors (excluding
    /// internal `title` tooltips, default `<summary>` nodes, and the input
    /// picker popup).
    fn authored_element_children(self, entity: Entity) -> impl Iterator<Item = Entity> + 'a {
        let in_picker = self.is_picker_node(entity);
        self.children(entity)
            .iter()
            .copied()
            .filter(move |&child| self.is_authored_element(in_picker, child))
    }

    /// Direction of the first strong character inside `entity` in tree order.
    fn first_strong_within(self, entity: Entity) -> Option<Direction> {
        self.text(entity).and_then(first_strong_direction).or_else(|| {
            self.children(entity)
                .iter()
                .copied()
                .filter(|&child| self.text_counts_around(child))
                .find_map(|child| self.first_strong_within(child))
        })
    }

    /// Whether text inside `entity` contributes to ancestor automatic
    /// directionality (`dir="auto"` / `<bdi>`).
    pub(crate) fn text_counts_around(self, entity: Entity) -> bool {
        if self.is_text(entity) {
            return true;
        }
        let Some(el) = self.elements.get(entity) else {
            return false;
        };
        el.tooltip_owner.is_none()
            && el.default_summary_owner.is_none()
            && !el.in_picker
            && !crate::systems::controls::is_text_input(self, entity)
            && participates_in_auto_directionality(&self, entity)
    }
}

impl DomAccess for UITreeView<'_, '_> {
    fn tag(&self, entity: Entity) -> &str {
        UITreeView::tag(*self, entity)
    }

    fn id(&self, entity: Entity) -> Option<&str> {
        UITreeView::id(*self, entity)
    }

    fn classes(&self, entity: Entity) -> &[String] {
        UITreeView::classes(*self, entity)
    }

    fn pseudo_state(&self, entity: Entity) -> PseudoState {
        UITreeView::pseudo_state(*self, entity)
    }

    fn parent_idx(&self, entity: Entity) -> Option<Entity> {
        UITreeView::parent(*self, entity)
    }

    fn child_count(&self, entity: Entity) -> usize {
        self.authored_element_children(entity).count()
    }

    fn child_at(&self, entity: Entity, position: usize) -> Option<Entity> {
        self.authored_element_children(entity).nth(position)
    }

    fn prev_element_sibling(&self, entity: Entity) -> Option<Entity> {
        let parent = self.parent(entity)?;
        let in_picker = self.is_picker_node(parent);
        let children = self.children(parent);
        let pos = children.iter().position(|&child| child == entity)?;
        children[..pos]
            .iter()
            .rev()
            .copied()
            .find(|&child| self.is_authored_element(in_picker, child))
    }

    fn next_element_sibling(&self, entity: Entity) -> Option<Entity> {
        let parent = self.parent(entity)?;
        let in_picker = self.is_picker_node(parent);
        let children = self.children(parent);
        let pos = children.iter().position(|&child| child == entity)?;
        children[pos + 1..]
            .iter()
            .copied()
            .find(|&child| self.is_authored_element(in_picker, child))
    }

    fn first_element_child(&self, entity: Entity) -> Option<Entity> {
        let in_picker = self.is_picker_node(entity);
        self.children(entity)
            .iter()
            .copied()
            .find(|&child| self.is_authored_element(in_picker, child))
    }

    fn last_element_child(&self, entity: Entity) -> Option<Entity> {
        let in_picker = self.is_picker_node(entity);
        self.children(entity)
            .iter()
            .rev()
            .copied()
            .find(|&child| self.is_authored_element(in_picker, child))
    }

    fn has_content(&self, entity: Entity) -> bool {
        let has_own_runtime_text = self
            .elements
            .get(entity)
            .and_then(|el| el.text.as_deref())
            .is_some_and(|text| !text.is_empty());
        has_own_runtime_text
            || self.children(entity).iter().copied().any(|child| {
                self.elements
                    .get(child)
                    .is_some_and(|el| el.tooltip_owner.is_none() && el.default_summary_owner.is_none() && !el.in_picker)
                    || UITreeView::text(*self, child).is_some_and(|text| !text.is_empty())
            })
    }

    fn attribute(&self, entity: Entity, name: &str) -> Option<&str> {
        UITreeView::value(*self, entity, name)
    }

    fn authored_attribute(&self, entity: Entity, name: &str) -> Option<&str> {
        UITreeView::authored_attribute(*self, entity, name)
    }

    fn inline_declarations(&self, entity: Entity) -> &[Declaration] {
        self.elements.get(entity).map_or(&[], |el| el.inline_declarations())
    }

    fn is_checked(&self, entity: Entity) -> bool {
        UITreeView::is_checked(*self, entity)
    }

    fn is_disabled(&self, entity: Entity) -> bool {
        acacia_ui_style::selector::is_control_disabled(self, entity, |dom, node| UITreeView::is_disabled(*dom, node))
    }

    fn is_enabled(&self, entity: Entity) -> bool {
        acacia_ui_style::selector::is_control_enabled(self, entity)
    }

    fn is_read_write(&self, entity: Entity) -> bool {
        let has_slot = self.element_children(entity).next().is_none() && self.direct_text_nodes(entity).count() <= 1;
        acacia_ui_style::selector::is_control_read_write(self, entity, has_slot)
    }

    fn is_in_range(&self, entity: Entity) -> bool {
        let raw = self.direct_text_content(entity);
        acacia_ui_style::selector::control_range_status(
            self.tag(entity),
            self.attribute(entity, "type"),
            self.attribute(entity, "min"),
            self.attribute(entity, "max"),
            raw.as_deref(),
        ) == Some(true)
    }

    fn is_out_of_range(&self, entity: Entity) -> bool {
        let raw = self.direct_text_content(entity);
        acacia_ui_style::selector::control_range_status(
            self.tag(entity),
            self.attribute(entity, "type"),
            self.attribute(entity, "min"),
            self.attribute(entity, "max"),
            raw.as_deref(),
        ) == Some(false)
    }

    fn is_default(&self, entity: Entity) -> bool {
        acacia_ui_style::selector::is_default_control(self, entity)
    }

    fn is_open(&self, entity: Entity) -> bool {
        match self.tag(entity) {
            "details" => acacia_ui_style::selector::has_open_attribute(self, entity),
            "dialog" => self.is_open_popup(entity) || acacia_ui_style::selector::has_open_attribute(self, entity),
            "select" => crate::systems::controls::select::is_open(*self, entity),
            _ => false,
        }
    }

    fn is_popover_open(&self, entity: Entity) -> bool {
        self.value(entity, "popover").is_some() && self.is_open_popup(entity)
    }

    fn is_modal(&self, entity: Entity) -> bool {
        self.tag(entity) == "dialog" && self.popups.entry(entity).is_some_and(|open| open.behavior.modal)
    }

    fn select_picker_owner(&self, entity: Entity) -> Option<Entity> {
        crate::systems::controls::select::popup_owner(*self, entity)
    }

    fn has_custom_state(&self, entity: Entity, state: UIStateId) -> bool {
        UITreeView::has_custom_state(*self, entity, state)
    }

    fn is_indeterminate(&self, entity: Entity) -> bool {
        UITreeView::is_indeterminate(*self, entity)
    }

    fn is_placeholder_shown(&self, entity: Entity) -> bool {
        crate::systems::controls::placeholder_display_text(*self, entity).is_some()
    }

    fn computed_display(&self, entity: Entity) -> Option<acacia_ui_style::Display> {
        self.try_style(entity).map(|s| s.display)
    }

    fn auto_directionality(&self, entity: Entity) -> Option<Direction> {
        if crate::systems::controls::is_text_input(*self, entity) {
            return self
                .direct_text_content(entity)
                .as_deref()
                .and_then(first_strong_direction);
        }
        self.first_strong_within(entity)
    }
}

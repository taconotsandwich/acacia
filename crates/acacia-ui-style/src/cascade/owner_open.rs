use acacia_core::Entity;
use acacia_text::Direction;
use acacia_ui_api::UIStateId;

use crate::property::Display;
use crate::pseudo::PseudoState;
use crate::selector::DomAccess;
use crate::specified::Declaration;

/// A tree that answers `:open` for one element from a given state and every
/// other question as the tree under it does.
///
/// A box the runtime styles as an owner's pseudo-element is up or down on its
/// own, which the owner's markup does not say, so the state is handed in and
/// a `:not(:open)::-acacia-tooltip` rule reads it the way
/// `select:open::picker(select)` reads a select.
pub(super) struct OwnerOpen<'a> {
    pub(super) dom: &'a dyn DomAccess,
    pub(super) owner: Entity,
    pub(super) open: bool,
}

impl DomAccess for OwnerOpen<'_> {
    fn tag(&self, idx: Entity) -> &str {
        self.dom.tag(idx)
    }

    fn id(&self, idx: Entity) -> Option<&str> {
        self.dom.id(idx)
    }

    fn classes(&self, idx: Entity) -> &[String] {
        self.dom.classes(idx)
    }

    fn pseudo_state(&self, idx: Entity) -> PseudoState {
        self.dom.pseudo_state(idx)
    }

    fn parent_idx(&self, idx: Entity) -> Option<Entity> {
        self.dom.parent_idx(idx)
    }

    fn child_count(&self, idx: Entity) -> usize {
        self.dom.child_count(idx)
    }

    fn child_at(&self, idx: Entity, position: usize) -> Option<Entity> {
        self.dom.child_at(idx, position)
    }

    fn prev_element_sibling(&self, idx: Entity) -> Option<Entity> {
        self.dom.prev_element_sibling(idx)
    }

    fn next_element_sibling(&self, idx: Entity) -> Option<Entity> {
        self.dom.next_element_sibling(idx)
    }

    fn first_element_child(&self, idx: Entity) -> Option<Entity> {
        self.dom.first_element_child(idx)
    }

    fn last_element_child(&self, idx: Entity) -> Option<Entity> {
        self.dom.last_element_child(idx)
    }

    fn has_content(&self, idx: Entity) -> bool {
        self.dom.has_content(idx)
    }

    fn attribute(&self, idx: Entity, name: &str) -> Option<&str> {
        self.dom.attribute(idx, name)
    }

    fn authored_attribute(&self, idx: Entity, name: &str) -> Option<&str> {
        self.dom.authored_attribute(idx, name)
    }

    fn inline_declarations(&self, idx: Entity) -> &[Declaration] {
        self.dom.inline_declarations(idx)
    }

    fn is_checked(&self, idx: Entity) -> bool {
        self.dom.is_checked(idx)
    }

    fn is_disabled(&self, idx: Entity) -> bool {
        self.dom.is_disabled(idx)
    }

    fn is_enabled(&self, idx: Entity) -> bool {
        self.dom.is_enabled(idx)
    }

    fn is_read_write(&self, idx: Entity) -> bool {
        self.dom.is_read_write(idx)
    }

    fn is_read_only(&self, idx: Entity) -> bool {
        self.dom.is_read_only(idx)
    }

    fn is_in_range(&self, idx: Entity) -> bool {
        self.dom.is_in_range(idx)
    }

    fn is_out_of_range(&self, idx: Entity) -> bool {
        self.dom.is_out_of_range(idx)
    }

    fn is_default(&self, idx: Entity) -> bool {
        self.dom.is_default(idx)
    }

    fn is_open(&self, idx: Entity) -> bool {
        if idx == self.owner {
            self.open
        } else {
            self.dom.is_open(idx)
        }
    }

    fn is_popover_open(&self, idx: Entity) -> bool {
        self.dom.is_popover_open(idx)
    }

    fn is_modal(&self, idx: Entity) -> bool {
        self.dom.is_modal(idx)
    }

    fn select_picker_owner(&self, idx: Entity) -> Option<Entity> {
        self.dom.select_picker_owner(idx)
    }

    fn has_custom_state(&self, idx: Entity, state: UIStateId) -> bool {
        self.dom.has_custom_state(idx, state)
    }

    fn is_indeterminate(&self, idx: Entity) -> bool {
        self.dom.is_indeterminate(idx)
    }

    fn is_placeholder_shown(&self, idx: Entity) -> bool {
        self.dom.is_placeholder_shown(idx)
    }

    fn computed_display(&self, idx: Entity) -> Option<Display> {
        self.dom.computed_display(idx)
    }

    fn auto_directionality(&self, idx: Entity) -> Option<Direction> {
        self.dom.auto_directionality(idx)
    }
}

impl super::StyleResolver {
    /// Resolve the built-in `title` hint tooltip box with its fixed UA look.
    pub fn resolve_builtin_tooltip(
        dom: &dyn DomAccess,
        owner: Entity,
        open: bool,
        element_style: &crate::computed::ComputedStyle,
        scope: super::StyleContext<'_>,
    ) -> crate::computed::ComputedStyle {
        Self::resolve_builtin_box(
            &super::user_agent::UA_TOOLTIP_STYLESHEET,
            dom,
            owner,
            open,
            element_style,
            scope,
        )
    }

    /// Resolve the built-in input picker popup box with its fixed UA look.
    pub fn resolve_builtin_picker(
        dom: &dyn DomAccess,
        owner: Entity,
        open: bool,
        element_style: &crate::computed::ComputedStyle,
        scope: super::StyleContext<'_>,
    ) -> crate::computed::ComputedStyle {
        Self::resolve_builtin_box(
            &super::user_agent::UA_PICKER_STYLESHEET,
            dom,
            owner,
            open,
            element_style,
            scope,
        )
    }

    fn resolve_builtin_box(
        sheet: &crate::parser::Stylesheet,
        dom: &dyn DomAccess,
        owner: Entity,
        open: bool,
        element_style: &crate::computed::ComputedStyle,
        scope: super::StyleContext<'_>,
    ) -> crate::computed::ComputedStyle {
        let dom = &OwnerOpen { dom, owner, open };
        let ua_layers = super::layers::LayerRankTable::empty();
        let mut matched: Vec<super::MatchedDeclaration<'_>> = Vec::new();
        let mut order = 0usize;
        Self::collect_matches(
            sheet,
            0,
            &ua_layers,
            super::CascadeOrigin::UserAgent,
            super::AppearanceGate::Always,
            dom,
            owner,
            None,
            scope,
            &mut matched,
            &mut order,
        );
        let container = scope.containers.query_container(owner, None);
        // Built-in tooltip and picker chrome measures from the surface's scaled
        // initial font size rather than the owner's or an author-pinned root's.
        let initial_font = scope.media.initial_font_size();
        let mut parent = element_style.clone();
        parent.font_size = initial_font;
        parent.root_font_size = initial_font;
        parent.root_line_height =
            crate::property::LineHeight::Normal.resolve(initial_font, acacia_text::FontUnitMetrics::default());
        super::cascade_with_container(matched, Some(&parent), scope, container).0
    }
}

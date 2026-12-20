use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, LazyLock};

mod blockify;
mod layers;
mod owner_open;
mod structure;
mod user_agent;
pub use blockify::blockify_display;
use layers::LayerRankTable;
pub use structure::{StructuralMatches, structural_matches};
use user_agent::{
    UA_BASE_SELECT_STYLESHEET, UA_CONTROL_DEFAULTS_STYLESHEET, UA_ENGINE_ELEMENTS_STYLESHEET,
    UA_FILE_SELECTOR_BUTTON_STYLESHEET, UA_PICKER_PARTS_STYLESHEET, UA_PICKER_STYLESHEET, UA_STYLESHEET,
    UA_TOOLTIP_STYLESHEET, ua_stylesheets,
};

use acacia_ui_api::UIPropertyId;

use crate::computed::ComputedStyle;
use crate::custom::{self, CustomDependencies, CustomProperties};
use crate::media::MediaEnvironment;
use crate::media::container::QueryContainers;
use crate::parser::{StyleRule, Stylesheet};
use crate::property::*;
use crate::pseudo::PseudoState;
use crate::selector::{DomAccess, LANG_ATTRIBUTE, PseudoElement, Specificity, StateReach, stated_language};
use crate::specified::{CssWideKeyword, Declaration, DeclarationTarget, SpecifiedValue, StyleDiagnostic};
use crate::units;

/// Where a declaration came from, in the order the cascade weighs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CascadeOrigin {
    UserAgent = 0,
    Author = 1,
}

/// Which appearances a declaration applies under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppearanceGate {
    /// Whatever the element's `appearance`.
    Always,
    /// The defaults of a replaceable control, dropped by `appearance: none`.
    ReplaceableControl,
    /// The defaults of a customizable select, kept only by `appearance: base-select`.
    BaseSelect,
}

/// The longhand `em` measures against, by the name its registry row states.
static FONT_SIZE: LazyLock<UIPropertyId> =
    LazyLock::new(|| registry::longhand_id("font-size").expect("`font-size` is a longhand"));

/// The longhands that choose the font `ch` and `ex` measure in.
static FONT_FAMILY: LazyLock<UIPropertyId> =
    LazyLock::new(|| registry::longhand_id("font-family").expect("`font-family` is a longhand"));

static FONT_WEIGHT: LazyLock<UIPropertyId> =
    LazyLock::new(|| registry::longhand_id("font-weight").expect("`font-weight` is a longhand"));

static FONT_STYLE: LazyLock<UIPropertyId> =
    LazyLock::new(|| registry::longhand_id("font-style").expect("`font-style` is a longhand"));

/// The longhand `lh` measures against.
static LINE_HEIGHT: LazyLock<UIPropertyId> =
    LazyLock::new(|| registry::longhand_id("line-height").expect("`line-height` is a longhand"));

/// The `color` longhand resolved before `currentcolor`-referencing declarations.
static COLOR: LazyLock<UIPropertyId> = LazyLock::new(|| registry::longhand_id("color").expect("`color` is a longhand"));

/// Controls with `appearance: none` strip replaceable UA control chrome.
static APPEARANCE: LazyLock<UIPropertyId> =
    LazyLock::new(|| registry::longhand_id("appearance").expect("`appearance` is a longhand"));

/// Inline direction settles before logical inset declarations compete with `left` and `right`.
static DIRECTION: LazyLock<UIPropertyId> =
    LazyLock::new(|| registry::longhand_id("direction").expect("`direction` is a longhand"));

pub struct StyleResolver;

/// What a rule's conditions and an element's units are answered against: the
/// surface the document is shown on, the boxes inside it that a `@container`
/// rule may ask about, and the fonts `ch` and `ex` measure in.
///
/// They travel together because the cascade asks all of them while it reads a
/// style, and none is anything the cascade can know by itself. A caller with
/// no query containers and no fonts passes [`StyleContext::on`], which answers
/// no container question, and so drops every rule written under one, and
/// measures `ch` and `ex` with the half em a font that states nothing gets.
#[derive(Clone, Copy)]
pub struct StyleContext<'a> {
    /// The surface the document is shown on.
    pub media: MediaEnvironment,
    /// The boxes a `@container` rule reads, found from the element being
    /// styled.
    pub containers: &'a dyn QueryContainers,
    /// The fonts an element's first available font is found in.
    pub fonts: &'a dyn units::FontMetrics,
}

impl StyleContext<'_> {
    /// A surface with no query containers and no fonts on it.
    pub fn on(media: MediaEnvironment) -> Self {
        StyleContext {
            media,
            containers: &(),
            fonts: &(),
        }
    }
}

/// One declaration that reached the cascade, with everything the cascade
/// orders it by. It borrows its specified value: the cascade decides which
/// declaration wins before any value is read, so a value that loses is never
/// copied and never read.
struct MatchedDeclaration<'a> {
    value: &'a SpecifiedValue,
    important: bool,
    layer_rank: usize,
    specificity: Specificity,
    source_order: usize,
    origin: CascadeOrigin,
    gate: AppearanceGate,
}

impl MatchedDeclaration<'_> {
    /// What the cascade orders this declaration by, weakest first.
    fn weight(&self) -> (u8, u8, usize, Specificity, usize) {
        let origin_rank = match (self.origin, self.important) {
            (CascadeOrigin::UserAgent, false) => 0,
            (CascadeOrigin::Author, false) => 1,
            (CascadeOrigin::Author, true) => 0,
            (CascadeOrigin::UserAgent, true) => 1,
        };
        let layer_weight = if self.important {
            usize::MAX - self.layer_rank
        } else {
            self.layer_rank
        };
        (
            u8::from(self.important),
            origin_rank,
            layer_weight,
            self.specificity,
            self.source_order,
        )
    }
}

impl StyleResolver {
    /// The computed style of one element.
    ///
    /// `scope` is what the cascade cannot know by itself: the surface the
    /// document is shown on, which decides which authored media conditions
    /// hold and carries the box the viewport units are hundredths of, and the
    /// query containers, which decide the same for the container conditions.
    pub fn resolve(
        dom: &dyn DomAccess,
        node_index: u32,
        parent_style: Option<&ComputedStyle>,
        stylesheets: &[Stylesheet],
        scope: StyleContext<'_>,
    ) -> ComputedStyle {
        Self::resolve_with_diagnostics(dom, node_index, parent_style, stylesheets, scope).0
    }

    /// Resolve, also returning a diagnostic for every longhand whose winning
    /// declaration the cascade could not read.
    ///
    /// The returned [`ComputedStyle`] is identical to what [`Self::resolve`]
    /// produces: a refused value leaves its longhand at the value it inherited
    /// or its initial one, exactly as if the declaration had never been
    /// written, and the diagnostic only says so out loud.
    pub fn resolve_with_diagnostics(
        dom: &dyn DomAccess,
        node_index: u32,
        parent_style: Option<&ComputedStyle>,
        stylesheets: &[Stylesheet],
        scope: StyleContext<'_>,
    ) -> (ComputedStyle, Vec<StyleDiagnostic>) {
        let svg_pres_decls = svg_presentation_declarations(dom, node_index);
        let author_layers = LayerRankTable::from_stylesheets(stylesheets, scope.media);
        let ua_layers = LayerRankTable::empty();
        let mut matched: Vec<MatchedDeclaration<'_>> = Vec::new();
        let mut order = 0usize;

        // Collect UA stylesheet matches first.
        Self::collect_matches(
            &UA_STYLESHEET,
            0,
            &ua_layers,
            CascadeOrigin::UserAgent,
            AppearanceGate::Always,
            dom,
            node_index,
            None,
            scope,
            &mut matched,
            &mut order,
        );
        Self::collect_matches(
            &UA_ENGINE_ELEMENTS_STYLESHEET,
            0,
            &ua_layers,
            CascadeOrigin::UserAgent,
            AppearanceGate::Always,
            dom,
            node_index,
            None,
            scope,
            &mut matched,
            &mut order,
        );
        Self::collect_matches(
            &UA_CONTROL_DEFAULTS_STYLESHEET,
            0,
            &ua_layers,
            CascadeOrigin::UserAgent,
            AppearanceGate::ReplaceableControl,
            dom,
            node_index,
            None,
            scope,
            &mut matched,
            &mut order,
        );
        Self::collect_matches(
            &UA_BASE_SELECT_STYLESHEET,
            0,
            &ua_layers,
            CascadeOrigin::UserAgent,
            AppearanceGate::BaseSelect,
            dom,
            node_index,
            None,
            scope,
            &mut matched,
            &mut order,
        );

        // SVG presentation attributes sit at author origin below all `@layer`
        // and unlayered CSS rules with zero specificity, so every CSS rule
        // (including `*`) overrides them while they beat UA rules and inheritance.
        for decl in &svg_pres_decls {
            matched.push(MatchedDeclaration {
                value: &decl.value,
                important: false,
                layer_rank: LayerRankTable::presentation_attr_rank(),
                specificity: [0; 3],
                source_order: order,
                origin: CascadeOrigin::Author,
                gate: AppearanceGate::Always,
            });
            order += 1;
        }

        // Then collect author stylesheet matches. A select's picker is also
        // reached by the `::picker(select)` rules its select matches, with the
        // picker's own state after the pseudo-element.
        let picker_owner = dom.select_picker_owner(node_index);
        for (sheet_index, stylesheet) in stylesheets.iter().enumerate() {
            Self::collect_matches(
                stylesheet,
                sheet_index,
                &author_layers,
                CascadeOrigin::Author,
                AppearanceGate::Always,
                dom,
                node_index,
                None,
                scope,
                &mut matched,
                &mut order,
            );
            if picker_owner.is_some() {
                Self::collect_matches(
                    stylesheet,
                    sheet_index,
                    &author_layers,
                    CascadeOrigin::Author,
                    AppearanceGate::Always,
                    dom,
                    node_index,
                    Some((PseudoElement::Picker, PseudoState::empty())),
                    scope,
                    &mut matched,
                    &mut order,
                );
            }
        }

        Self::collect_declarations(
            dom.inline_declarations(node_index),
            author_layers.unlayered_rank(),
            CascadeOrigin::Author,
            &mut matched,
            &mut order,
        );

        let container = scope.containers.query_container(node_index, None);
        let (mut style, diagnostics) = cascade_with_container(matched, parent_style, scope, container);
        let parent_display = blockify::layout_parent_display(dom, node_index, parent_style);
        blockify::apply_blockification(&mut style, parent_display, parent_style.is_none());
        if let Some(lang) = dom.attribute(node_index, LANG_ATTRIBUTE) {
            style.language = stated_language(lang).map(Arc::from);
        }
        let is_replaced = matches!(dom.tag(node_index), "img" | "video" | "svg" | "canvas");
        if let Some(parent) = parent_style
            && !stops_text_decoration_propagation(&style, is_replaced)
        {
            let has_own_line = !style.text_decoration_line.is_none();
            style.propagate_text_decoration_from(parent, has_own_line);
        }
        // `content` belongs to a derived box, not to the element the box hangs
        // off. A rule that declares it on the element itself is read like any
        // other and then dropped here, so an element's own style always says
        // there is no box -- which is what the runtime asks it.
        style.content = GeneratedContent::Normal;
        (style, diagnostics)
    }

    /// The computed style of one pseudo-element of `node_index`, or `None`
    /// when no rule gives it one.
    ///
    /// A pseudo-element is styled through the element it hangs off, so its
    /// style inherits from `element_style` and nothing else: it is not in the
    /// tree, so it has no parent of its own, and the element it belongs to is
    /// the only thing above it. Only authored rules reach it -- the UA sheet
    /// says nothing about pseudo-elements, and the element's inline style and
    /// its runtime overrides are declarations about the element itself. A slot
    /// no rule names has no style rather than an initial one, so a document
    /// nobody wrote a `::selection` rule in carries no selection style at all.
    pub fn resolve_pseudo_element(
        dom: &dyn DomAccess,
        node_index: u32,
        slot: PseudoElement,
        part_state: PseudoState,
        element_style: &ComputedStyle,
        stylesheets: &[Stylesheet],
        scope: StyleContext<'_>,
    ) -> Option<ComputedStyle> {
        let author_layers = LayerRankTable::from_stylesheets(stylesheets, scope.media);
        let mut matched: Vec<MatchedDeclaration<'_>> = Vec::new();
        let mut order = 0usize;

        for (sheet_index, stylesheet) in stylesheets.iter().enumerate() {
            Self::collect_matches(
                stylesheet,
                sheet_index,
                &author_layers,
                CascadeOrigin::Author,
                AppearanceGate::Always,
                dom,
                node_index,
                Some((slot, part_state)),
                scope,
                &mut matched,
                &mut order,
            );
        }
        if matched.is_empty() {
            return None;
        }
        let container = scope.containers.query_container(node_index, None);
        let mut style = cascade_with_container(matched, Some(element_style), scope, container).0;
        if matches!(slot, PseudoElement::Before | PseudoElement::After) {
            let parent_display = blockify::pseudo_layout_parent_display(dom, node_index, element_style);
            blockify::apply_blockification(&mut style, parent_display, false);
            if !stops_text_decoration_propagation(&style, false) {
                let has_own_line = !style.text_decoration_line.is_none();
                style.propagate_text_decoration_from(element_style, has_own_line);
            }
        }
        // An authored `attr(name)` is read once, here, against the element the
        // rule was written on: the parser had no element and everything
        // downstream is handed a box rather than a document, so this is the
        // one place that knows both. What it reads is what the document gave
        // the element, never what a runtime surface wrote over it, so a
        // derived box is settled by the document alone and no value written at
        // runtime can change what one holds.
        style.content = style
            .content
            .resolve_attr(|name| dom.authored_attribute(node_index, name).map(str::to_owned));
        Some(style)
    }

    /// Resolve a box the runtime hangs off an element and styles as one of
    /// its pseudo-elements: the `::-acacia-tooltip` hint, the
    /// `::-acacia-picker` popup and a file input's `::file-selector-button`.
    /// Matching author rules layer over the
    /// user-agent defaults for `slot`, and the box inherits from
    /// `element_style`, the element it belongs to.
    ///
    /// `open` is whether the box is up. It is what `:open` answers for the
    /// owner while the box is resolved, so a closed box is hidden by
    /// `:not(:open)::-acacia-tooltip` and its picker twin, and a page shows
    /// or hides it with a rule of its own.
    pub fn resolve_owned_box(
        dom: &dyn DomAccess,
        node_index: u32,
        slot: PseudoElement,
        open: bool,
        element_style: &ComputedStyle,
        stylesheets: &[Stylesheet],
        scope: StyleContext<'_>,
    ) -> ComputedStyle {
        let dom = &owner_open::OwnerOpen {
            dom,
            owner: node_index,
            open,
        };
        let author_layers = LayerRankTable::from_stylesheets(stylesheets, scope.media);
        let ua_layers = LayerRankTable::empty();
        let mut matched: Vec<MatchedDeclaration<'_>> = Vec::new();
        let mut order = 0usize;
        let defaults = match slot {
            PseudoElement::Tooltip => Some(&*UA_TOOLTIP_STYLESHEET),
            PseudoElement::InputPicker => Some(&*UA_PICKER_STYLESHEET),
            PseudoElement::FileSelectorButton => Some(&*UA_FILE_SELECTOR_BUTTON_STYLESHEET),
            _ => None,
        };
        if let Some(sheet) = defaults {
            Self::collect_matches(
                sheet,
                0,
                &ua_layers,
                CascadeOrigin::UserAgent,
                AppearanceGate::Always,
                dom,
                node_index,
                Some((slot, PseudoState::empty())),
                scope,
                &mut matched,
                &mut order,
            );
        }
        for (sheet_index, stylesheet) in stylesheets.iter().enumerate() {
            Self::collect_matches(
                stylesheet,
                sheet_index,
                &author_layers,
                CascadeOrigin::Author,
                AppearanceGate::Always,
                dom,
                node_index,
                Some((slot, PseudoState::empty())),
                scope,
                &mut matched,
                &mut order,
            );
        }
        let container = scope.containers.query_container(node_index, None);
        cascade_with_container(matched, Some(element_style), scope, container).0
    }

    /// Resolve one node inside an input's picker popup. What the popup holds
    /// is the runtime's own, as a browser's picker is: only the user-agent
    /// sheets reach it, never an author rule, and it inherits from the node
    /// it sits in, so an author styles it through the `::-acacia-picker` box
    /// around it. Declarations the runtime writes on the node itself, such
    /// as where a thumb stands, apply last.
    pub fn resolve_picker_part(
        dom: &dyn DomAccess,
        node_index: u32,
        parent_style: &ComputedStyle,
        scope: StyleContext<'_>,
    ) -> ComputedStyle {
        let ua_layers = LayerRankTable::empty();
        let mut matched: Vec<MatchedDeclaration<'_>> = Vec::new();
        let mut order = 0usize;
        for stylesheet in [
            &*UA_STYLESHEET,
            &*UA_ENGINE_ELEMENTS_STYLESHEET,
            &*UA_PICKER_PARTS_STYLESHEET,
        ] {
            Self::collect_matches(
                stylesheet,
                0,
                &ua_layers,
                CascadeOrigin::UserAgent,
                AppearanceGate::Always,
                dom,
                node_index,
                None,
                scope,
                &mut matched,
                &mut order,
            );
        }
        Self::collect_declarations(
            dom.inline_declarations(node_index),
            ua_layers.unlayered_rank(),
            CascadeOrigin::Author,
            &mut matched,
            &mut order,
        );
        let container = scope.containers.query_container(node_index, None);
        let mut style = cascade_with_container(matched, Some(parent_style), scope, container).0;
        let parent_display = blockify::layout_parent_display(dom, node_index, Some(parent_style));
        blockify::apply_blockification(&mut style, parent_display, false);
        style.content = GeneratedContent::Normal;
        style
    }

    /// Collect every declaration in one stylesheet that reaches what is being
    /// styled: the element itself when `slot` is `None`, and one of its
    /// pseudo-elements when it names one.
    #[allow(clippy::too_many_arguments)]
    fn collect_matches<'a>(
        stylesheet: &'a Stylesheet,
        sheet_index: usize,
        layers: &LayerRankTable,
        origin: CascadeOrigin,
        gate: AppearanceGate,
        dom: &dyn DomAccess,
        node_index: u32,
        slot: Option<(PseudoElement, PseudoState)>,
        scope: StyleContext<'_>,
        matched: &mut Vec<MatchedDeclaration<'a>>,
        order: &mut usize,
    ) {
        let picker_owner = match slot {
            Some((PseudoElement::Picker, _)) => dom.select_picker_owner(node_index),
            _ => None,
        };
        let subject = picker_owner.unwrap_or(node_index);
        for (rule_index, selector_index) in stylesheet.rules.candidates(dom, subject) {
            let rule = &stylesheet.rules[rule_index];
            // A rule written under a condition reaches the cascade only while
            // that condition holds, so a block that is not in force matches
            // nothing rather than losing to something later.
            if !rule.applies_in(scope.media) || !rule.applies_to(scope.containers, subject) {
                continue;
            }
            let selector = &rule.selectors[selector_index];
            let matched_here = picker_owner
                .map_or_else(
                    || selector.matches_pseudo(dom, node_index, slot),
                    |owner| selector.matches_picker(dom, owner, node_index),
                )
                .then(|| selector.specificity());
            if let Some(spec) = matched_here {
                let layer_rank = layers.rank_of(sheet_index, &rule.layer);
                for declaration in &rule.declarations {
                    matched.push(MatchedDeclaration {
                        value: &declaration.value,
                        important: declaration.important,
                        layer_rank,
                        specificity: spec,
                        source_order: *order,
                        origin,
                        gate,
                    });
                    *order += 1;
                }
            }
        }
    }

    /// Collect declarations written on the element itself: its `style`
    /// attribute and its runtime style overrides. Both outweigh every selector,
    /// so both carry the highest specificity; what separates them is their
    /// origin, which is what a runtime override beats an authored one with.
    fn collect_declarations<'a>(
        declarations: &'a [Declaration],
        unlayered_rank: usize,
        origin: CascadeOrigin,
        matched: &mut Vec<MatchedDeclaration<'a>>,
        order: &mut usize,
    ) {
        for declaration in declarations {
            matched.push(MatchedDeclaration {
                value: &declaration.value,
                important: declaration.important,
                layer_rank: unlayered_rank,
                specificity: [usize::MAX; 3],
                source_order: *order,
                origin,
                gate: AppearanceGate::Always,
            });
            *order += 1;
        }
    }
}

fn svg_presentation_declarations(dom: &dyn DomAccess, node_index: u32) -> Vec<Declaration> {
    if !matches!(dom.tag(node_index), "svg" | "path" | "circle" | "line" | "rect") {
        return Vec::new();
    }
    let mut decls = Vec::new();
    for attr in ["fill", "stroke", "stroke-linecap", "stroke-linejoin"] {
        let Some(value) = dom.attribute(node_index, attr) else {
            continue;
        };
        if value.contains(';') || value.contains('{') || value.contains('}') {
            continue;
        }
        let css = format!("{attr}: {value};");
        for decl in crate::parser::parse_inline_style(&css) {
            if !decl.important {
                decls.push(decl);
            }
        }
    }
    decls
}

/// Weigh every declaration that reached the cascade and read the winners into
/// one computed style.
///
/// This is the half of resolving that does not depend on what is being styled:
/// an element and one of its pseudo-elements collect different declarations
/// and then settle them in exactly the same order, against whatever they
/// inherit from.
#[cfg(test)]
fn cascade(
    matched: Vec<MatchedDeclaration<'_>>,
    parent_style: Option<&ComputedStyle>,
    scope: StyleContext<'_>,
) -> (ComputedStyle, Vec<StyleDiagnostic>) {
    cascade_with_container(matched, parent_style, scope, None)
}

fn cascade_with_container(
    mut matched: Vec<MatchedDeclaration<'_>>,
    parent_style: Option<&ComputedStyle>,
    scope: StyleContext<'_>,
    container: Option<crate::media::container::ContainerBox>,
) -> (ComputedStyle, Vec<StyleDiagnostic>) {
    matched.sort_by_key(MatchedDeclaration::weight);

    let mut style = parent_style.map(ComputedStyle::inherited_from).unwrap_or_default();
    let mut diagnostics = Vec::new();
    let initial_winners = winning_declarations(&matched, Direction::Ltr, None, None);

    let (mut environment, mut reads, mut declares) =
        custom_environment(&style.custom_properties, &matched, &initial_winners);
    let mut winners = winning_declarations(&matched, Direction::Ltr, Some(&environment), Some(&mut reads));

    // Until the element settles its own font, its units stand for its
    // parent's: what it inherited is the parent's font and line height.
    let inherited_metrics = font_unit_metrics(scope.fonts, &style);
    let mut context = units::Context {
        font_size: style.font_size,
        root_font_size: style.root_font_size,
        line_height: style.line_height.resolve(style.font_size, inherited_metrics),
        root_line_height: style.root_line_height,
        font_metrics: units::FontUnitMetrics::default(),
        viewport: scope.media.viewport,
        container,
        safe_area: scope.media.safe_area,
        keyboard_inset_bottom: scope.media.keyboard_inset_bottom,
    };
    let mut dependencies = units::UnitDependencies::default();

    let appearance_winner = winners
        .iter()
        .copied()
        .find(|&index| matched[index].value.longhand() == Some(*APPEARANCE));
    if let Some(index) = appearance_winner {
        apply_declaration(
            matched[index].value,
            &environment,
            &context,
            &mut style,
            parent_style,
            &mut dependencies,
            &mut diagnostics,
        );
        let appearance = style.appearance;
        let before = matched.len();
        matched.retain(|declaration| match declaration.gate {
            AppearanceGate::Always => true,
            AppearanceGate::ReplaceableControl => appearance != Appearance::None,
            AppearanceGate::BaseSelect => appearance == Appearance::BaseSelect,
        });
        if matched.len() != before {
            let stripped_winners = winning_declarations(&matched, Direction::Ltr, None, None);
            (environment, reads, declares) = custom_environment(&style.custom_properties, &matched, &stripped_winners);
            winners = winning_declarations(&matched, Direction::Ltr, Some(&environment), Some(&mut reads));
        }
    }

    let direction_winner = winners
        .iter()
        .copied()
        .find(|&index| matched[index].value.longhand() == Some(*DIRECTION));
    if let Some(index) = direction_winner {
        apply_declaration(
            matched[index].value,
            &environment,
            &context,
            &mut style,
            parent_style,
            &mut dependencies,
            &mut diagnostics,
        );
    }
    if style.direction == Direction::Rtl {
        winners = winning_declarations(&matched, Direction::Rtl, Some(&environment), Some(&mut reads));
    }

    // `em`, `ch`, `ex` and `lh` stand for the element's own font and line
    // height, so the declarations that decide those are read first, and every
    // other declaration is read against what they settled on. In `font-size`
    // those units are still the parent's, because that declaration is what
    // decides them, and so is `lh` in `line-height`. `rem` and `rlh` are the
    // root's, which the root element settles for its whole subtree; in the
    // root's own `font-size` and `line-height` they are still the initial
    // ones (CSS Values 4 § 6.1.1).
    let winner_of = |longhand: UIPropertyId| {
        winners
            .iter()
            .copied()
            .find(|&index| matched[index].value.longhand() == Some(longhand))
    };
    let font_size = winner_of(*FONT_SIZE);
    if let Some(index) = font_size {
        context.font_metrics = font_unit_metrics(scope.fonts, &style);
        apply_declaration(
            matched[index].value,
            &environment,
            &context,
            &mut style,
            parent_style,
            &mut dependencies,
            &mut diagnostics,
        );
    }
    context.font_size = style.font_size;
    if parent_style.is_none() {
        style.root_font_size = style.font_size;
    }
    context.root_font_size = style.root_font_size;

    let font_face = [*FONT_FAMILY, *FONT_WEIGHT, *FONT_STYLE].map(winner_of);
    for index in font_face.into_iter().flatten() {
        apply_declaration(
            matched[index].value,
            &environment,
            &context,
            &mut style,
            parent_style,
            &mut dependencies,
            &mut diagnostics,
        );
    }
    context.font_metrics = font_unit_metrics(scope.fonts, &style);

    let line_height = winner_of(*LINE_HEIGHT);
    if let Some(index) = line_height {
        apply_declaration(
            matched[index].value,
            &environment,
            &context,
            &mut style,
            parent_style,
            &mut dependencies,
            &mut diagnostics,
        );
    }
    context.line_height = style.line_height.resolve(style.font_size, context.font_metrics);
    if parent_style.is_none() {
        style.root_line_height = context.line_height;
    }
    context.root_line_height = style.root_line_height;

    let color_winner = winner_of(*COLOR);
    if let Some(index) = color_winner {
        apply_declaration(
            matched[index].value,
            &environment,
            &context,
            &mut style,
            parent_style,
            &mut dependencies,
            &mut diagnostics,
        );
    }

    let [font_family, font_weight, font_style] = font_face;
    let read_first = [
        font_size,
        font_family,
        font_weight,
        font_style,
        line_height,
        color_winner,
    ];
    for &index in &winners {
        if read_first.contains(&Some(index)) {
            continue;
        }
        let value = matched[index].value;
        if value.longhand() == Some(*APPEARANCE)
            || value.longhand() == Some(*DIRECTION)
            || value.custom_property().is_some()
        {
            continue;
        }
        apply_declaration(
            value,
            &environment,
            &context,
            &mut style,
            parent_style,
            &mut dependencies,
            &mut diagnostics,
        );
    }

    style.collapse_unstyled_line_widths();
    style.sync_current_border_colors();
    style.text_align = style.text_align_spec.resolve(style.direction);
    style.custom_properties = environment;
    style.custom_dependencies = CustomDependencies::new(reads, declares);
    style.unit_dependencies = dependencies;
    (style, diagnostics)
}

/// The `ch` and `ex` of the first available font of the font `style` asks for.
fn font_unit_metrics(fonts: &dyn units::FontMetrics, style: &ComputedStyle) -> units::FontUnitMetrics {
    fonts.unit_metrics(&style.font_family, style.font_weight, style.font_style)
}

fn stops_text_decoration_propagation(style: &ComputedStyle, is_replaced: bool) -> bool {
    is_replaced
        || matches!(
            style.display,
            Display::InlineBlock | Display::InlineFlex | Display::InlineGrid | Display::InlineTable
        )
        || style.float != Float::None
        || matches!(style.position, Position::Absolute | Position::Fixed)
}

/// Custom properties are resolved before anything reads them: a
/// longhand's value can name one, and one can name another.
fn custom_environment<'a>(
    inherited: &Arc<CustomProperties>,
    matched: &[MatchedDeclaration<'a>],
    winners: &[usize],
) -> (Arc<CustomProperties>, BTreeSet<String>, BTreeSet<String>) {
    let mut declared: BTreeMap<&str, &SpecifiedValue> = BTreeMap::new();
    let mut reads: BTreeSet<String> = BTreeSet::new();
    for &index in winners {
        let value = matched[index].value;
        reads.extend(value.references().iter().cloned());
        if let Some(name) = value.custom_property() {
            declared.insert(name, value);
        }
    }
    let environment = custom::environment(inherited, &declared);
    let declares = declared
        .iter()
        .filter(|(_, value)| {
            !matches!(
                value.wide_keyword_kind(),
                Some(CssWideKeyword::Inherit | CssWideKeyword::Unset)
            )
        })
        .map(|(name, _)| (*name).to_owned())
        .collect();
    (environment, reads, declares)
}

/// Whether an attribute feeds the cascade or a selector in the UA or author stylesheets.
pub fn attribute_affects_style(stylesheets: &[Stylesheet], name: &str) -> bool {
    name == LANG_ATTRIBUTE
        || ua_stylesheets()
            .into_iter()
            .chain(stylesheets)
            .any(|sheet| sheet.rules.reads_attribute(name))
}

/// Whether any rule in these stylesheets is written for one pseudo-element.
///
/// Resolving a pseudo-element costs a cascade of its own, so a document that
/// authors none answers this once rather than paying for a resolve per
/// element that turns up nothing.
pub fn any_rule_targets(stylesheets: &[Stylesheet], slot: PseudoElement) -> bool {
    stylesheets.iter().any(|stylesheet| {
        stylesheet.rules.iter().any(|rule| {
            rule.selectors
                .iter()
                .any(|selector| selector.pseudo_element() == Some(slot))
        })
    })
}

/// How far flipping the interaction states in `changed` on `node` carries
/// into the document's winning declarations.
///
/// `:hover` holds on every element the pointer is inside, so a pointer that
/// crosses from one panel to another flips it on each element it left or
/// entered, the panels themselves included. Restyling each of those with
/// everything inside it would restyle most of the document for a change a
/// few rules read: only a rule that reads a flipped state, of an element its
/// other conditions hold on, can answer differently, and only as far as its
/// combinators carry.
pub fn state_flip_reach(
    dom: &dyn DomAccess,
    stylesheets: &[Stylesheet],
    node: u32,
    changed: PseudoState,
) -> StateReach {
    ua_stylesheets()
        .into_iter()
        .chain(stylesheets)
        .flat_map(|sheet| &sheet.rules)
        .flat_map(|rule| &rule.selectors)
        .map(|selector| selector.state_reach(dom, node, changed))
        .max()
        .unwrap_or(StateReach::Nowhere)
}

/// Read one winning declaration and give its longhand what it says, keeping
/// what the reading depended on and reporting a value the grammar refused.
fn apply_declaration(
    value: &SpecifiedValue,
    environment: &CustomProperties,
    context: &units::Context,
    style: &mut ComputedStyle,
    parent_style: Option<&ComputedStyle>,
    dependencies: &mut units::UnitDependencies,
    diagnostics: &mut Vec<StyleDiagnostic>,
) {
    match value.apply_to_style_in_cascade(environment, context, style, parent_style) {
        Ok(decl_deps) => {
            *dependencies = dependencies.union(decl_deps);
        }
        Err(diagnostic) => diagnostics.push(*diagnostic),
    }
}

/// Every element whose winning declarations can differ because the surface
/// moved from `previous` to `current`.
///
/// A media condition is a function of the surface alone, so this is answered
/// without holding any state from the last resolution: the facts that moved
/// name the conditions that could answer differently, evaluating those on both
/// surfaces says which ones actually did, and only the rules that flipped are
/// matched against the document. A resize that no condition reads, or that
/// leaves every answer where it was, matches nothing.
pub fn condition_flip_readers(
    dom: &dyn DomAccess,
    candidates: impl IntoIterator<Item = u32>,
    stylesheets: &[Stylesheet],
    previous: MediaEnvironment,
    current: MediaEnvironment,
) -> Vec<u32> {
    let changed = previous.changed(current);
    if changed.is_empty() {
        return Vec::new();
    }
    let flipped: Vec<&StyleRule> = stylesheets
        .iter()
        .flat_map(|sheet| &sheet.rules)
        .filter(|rule| match &rule.condition {
            Some(condition) => {
                condition.facts().intersects(changed) && condition.matches(previous) != condition.matches(current)
            }
            None => false,
        })
        .collect();
    if flipped.is_empty() {
        return Vec::new();
    }

    let mut readers = Vec::new();
    for index in candidates {
        let matched = flipped
            .iter()
            .any(|rule| rule.selectors.iter().any(|selector| selector.matches(dom, index)));
        if matched {
            readers.push(index);
        }
    }
    readers
}

/// Every element whose winning declarations can differ because the boxes the
/// `@container` rules read moved from `previous` to `current`.
///
/// A container condition is asked of a box found from the element it is asked
/// for, so unlike a media condition it can answer differently for two elements
/// under the same rule: the flip is decided per element rather than once per
/// stylesheet. A layout pass that moves no box a rule reads, or that leaves
/// every answer where it was, matches nothing and settles there.
pub fn container_flip_readers(
    dom: &dyn DomAccess,
    candidates: impl IntoIterator<Item = u32>,
    stylesheets: &[Stylesheet],
    media: MediaEnvironment,
    previous: &dyn QueryContainers,
    current: &dyn QueryContainers,
) -> Vec<u32> {
    let conditional: Vec<&StyleRule> = stylesheets
        .iter()
        .flat_map(|sheet| &sheet.rules)
        .filter(|rule| !rule.containers.is_empty() && rule.applies_in(media))
        .collect();
    if conditional.is_empty() {
        return Vec::new();
    }

    let mut readers = Vec::new();
    for index in candidates {
        let flipped = conditional.iter().any(|rule| {
            rule.applies_to(previous, index) != rule.applies_to(current, index)
                && rule.selectors.iter().any(|selector| selector.matches(dom, index))
        });
        if flipped {
            readers.push(index);
        }
    }
    readers
}

/// The index of every declaration that wins its longhand, in cascade order.
///
/// A declaration a weightier one beats gives its longhand nothing, so the
/// cascade never reads its value: only the declaration an element actually
/// takes is turned into a computed value.
fn winning_declarations(
    matched: &[MatchedDeclaration<'_>],
    direction: Direction,
    environment: Option<&CustomProperties>,
    mut extra_reads: Option<&mut BTreeSet<String>>,
) -> Vec<usize> {
    let mut won: HashSet<Cow<'_, DeclarationTarget>> = HashSet::with_capacity(matched.len());
    let mut reverted_below: HashMap<Cow<'_, DeclarationTarget>, CascadeOrigin> = HashMap::new();
    let mut winners = Vec::new();
    for (index, declaration) in matched.iter().enumerate().rev() {
        let target = declaration.value.effective_target(direction);
        if won.contains(&target) {
            continue;
        }
        if let Some(ceiling) = reverted_below.get(&target)
            && declaration.origin >= *ceiling
        {
            continue;
        }
        let is_revert = declaration.value.wide_keyword_kind() == Some(CssWideKeyword::Revert)
            || (declaration.value.custom_property().is_none()
                && environment.is_some_and(|env| {
                    declaration.value.substituted_wide_keyword(env) == Some(CssWideKeyword::Revert)
                }));
        if is_revert {
            if let Some(reads) = extra_reads.as_deref_mut() {
                reads.extend(declaration.value.references().iter().cloned());
            }
            reverted_below.insert(target, declaration.origin);
            continue;
        }
        won.insert(target);
        winners.push(index);
    }
    winners.reverse();
    winners
}

#[cfg(test)]
#[path = "tests/cascade/mod.rs"]
mod tests;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, LazyLock};

mod structure;
pub use structure::{StructuralMatches, structural_matches};

use acacia_ui_api::UiPropertyId;

use crate::computed::ComputedStyle;
use crate::custom::{self, CustomDependencies, CustomProperties};
use crate::media::MediaEnvironment;
use crate::media::container::QueryContainers;
use crate::parser::{StyleRule, Stylesheet};
use crate::property::*;
use crate::pseudo::PseudoState;
use crate::selector::{DomAccess, PseudoElement, StateReach};
use crate::specified::{CssWideKeyword, Declaration, DeclarationTarget, SpecifiedValue, StyleDiagnostic};
use crate::units;

/// Where a declaration came from, in the order the cascade weighs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CascadeOrigin {
    UserAgent = 0,
    Author = 1,
}

const UA_CSS: &str = r#"
html, body, div, p, h1, h2, h3, h4, h5, h6, ul, ol, dl, dt, dd,
section, article, nav, aside, header, footer, main, figure, figcaption,
blockquote, pre, form, fieldset, legend, hr, address, details, summary,
optgroup, acacia-tabs, acacia-split-view, dialog,
acacia-tab, acacia-tab-panel, path, circle, line, rect, option, menu { display: block; }
[popover] { display: block; position-area: bottom span-right; }
[popover="hint"] { position-area: top; position-try-fallbacks: flip-block; }
dialog {
    position: absolute;
    inset-inline-start: 0;
    inset-inline-end: 0;
    width: fit-content;
    height: fit-content;
    margin: auto;
    border: solid;
    padding: 1em;
}
dialog:modal {
    position: fixed;
    overflow: auto;
    inset-block: 0;
    max-width: calc(100% - 6px - 2em);
    max-height: calc(100% - 6px - 2em);
}
li { display: list-item; }
details > summary:first-of-type { display: list-item; list-style: disclosure-closed inside; padding-left: 1.25em; }
details:open > summary:first-of-type { list-style-type: disclosure-open; }
img, video, svg, canvas,
progress, button, input, select, textarea { display: inline-block; }
kbd[acacia-input-action] { display: inline-block; }
head, style, script, link, meta, title, template, colgroup, col { display: none; }
[hidden] { display: none; }

body { margin: 8px; }
h1 { font-size: 2em; font-weight: 700; margin: 0.67em 0; }
h2 { font-size: 1.5em; font-weight: 700; margin: 0.83em 0; }
h3 { font-size: 1.17em; font-weight: 700; margin: 1em 0; }
h4 { font-size: 1em; font-weight: 700; margin: 1.33em 0; }
h5 { font-size: 0.83em; font-weight: 700; margin: 1.67em 0; }
h6 { font-size: 0.67em; font-weight: 700; margin: 2.33em 0; }
p, ul, ol, dl, pre, blockquote, figure { margin: 1em 0; }
blockquote, figure { margin-left: 40px; margin-right: 40px; }
ul, ol { padding-left: 40px; }
dd { margin-left: 40px; }
fieldset {
    margin: 0 2px;
    padding: 0.35em 0.75em 0.625em;
    border-width: 1px;
    border-style: solid;
    border-color: #c0c0c0;
}
strong, b { font-weight: 700; }
em, i { font-style: italic; }
u { text-decoration-line: underline; }
s { text-decoration-line: line-through; }
bdi { unicode-bidi: isolate; }
bdo { unicode-bidi: bidi-override; }
[dir="ltr" i] { direction: ltr; }
[dir="rtl" i] { direction: rtl; }
[dir="auto" i] { unicode-bidi: plaintext; }
small { font-size: 0.83em; }
sub { font-size: 0.83em; vertical-align: sub; }
sup { font-size: 0.83em; vertical-align: super; }
code, pre { font-family: monospace; }
pre { white-space: pre; }
a[href] { color: #0000ee; text-decoration-line: underline; cursor: pointer; }
hr { border-style: solid; border-width: 1px; margin: 0.5em 0; }
table { display: table; }
colgroup, col { display: none; }
thead { display: table-header-group; }
tbody { display: table-row-group; }
tfoot { display: table-footer-group; }
tr { display: table-row; }
th, td { display: table-cell; vertical-align: middle; }
th { font-weight: 700; text-align: center; }

input { touch-action: none; }
input, button, select, textarea, progress, meter, acacia-split-view { appearance: auto; }
acacia-list-view, acacia-tree-view, table[acacia-items] { position: relative; display: block; overflow-y: auto; }
table[acacia-items] > thead { display: block; }
table[acacia-items] tr { display: flex; flex-direction: row; }
table[acacia-items] > thead > tr { min-height: 24px; flex-shrink: 0; }
table[acacia-items] th, table[acacia-items] td { display: block; overflow: hidden; }
table[acacia-items] > tbody { display: none; }
th[acacia-sortable] { cursor: pointer; }
"#;

const UA_CONTROL_DEFAULTS_CSS: &str = r#"
button {
    box-sizing: border-box;
    background-color: #efefef;
    border-width: 1px;
    border-style: solid;
    border-color: #767676;
    border-radius: 2px;
    padding: 1px 6px;
    color: #000000;
    cursor: default;
}
input, textarea {
    background-color: #ffffff;
    border-width: 1px;
    border-style: solid;
    border-color: #767676;
    border-radius: 2px;
    padding: 1px 2px;
    color: #000000;
    cursor: text;
}
select {
    box-sizing: border-box;
    background-color: #efefef;
    border-width: 1px;
    border-style: solid;
    border-color: #767676;
    border-radius: 2px;
    padding: 1px 4px;
    color: #000000;
}
input[type="checkbox"], input[type="radio"], input[type="range"] {
    padding: 0;
    border-width: 0;
    background-color: transparent;
    cursor: default;
}
"#;

/// The longhand `em` measures against, by the name its registry row states.
static FONT_SIZE: LazyLock<UiPropertyId> =
    LazyLock::new(|| registry::longhand_id("font-size").expect("`font-size` is a longhand"));

/// The `color` longhand resolved before `currentcolor`-referencing declarations.
static COLOR: LazyLock<UiPropertyId> = LazyLock::new(|| registry::longhand_id("color").expect("`color` is a longhand"));

/// Controls with `appearance: none` strip replaceable UA control chrome.
static APPEARANCE: LazyLock<UiPropertyId> =
    LazyLock::new(|| registry::longhand_id("appearance").expect("`appearance` is a longhand"));

/// Inline direction settles before logical inset declarations compete with `left` and `right`.
static DIRECTION: LazyLock<UiPropertyId> =
    LazyLock::new(|| registry::longhand_id("direction").expect("`direction` is a longhand"));

static UA_STYLESHEET: LazyLock<Stylesheet> =
    LazyLock::new(|| crate::parser::parse_stylesheet(UA_CSS).expect("UA stylesheet must parse"));

static UA_CONTROL_DEFAULTS_STYLESHEET: LazyLock<Stylesheet> = LazyLock::new(|| {
    crate::parser::parse_stylesheet(UA_CONTROL_DEFAULTS_CSS).expect("UA control defaults stylesheet must parse")
});

const UA_TOOLTIP_CSS: &str = r#"
*::-acacia-tooltip {
    display: block;
    position-area: top;
    position-try-fallbacks: flip-block;
    margin: 6px 0;
    padding: 4px 8px;
    max-width: 260px;
    font-size: 12px;
    color: #f0f0f5;
    background-color: #1c1d24;
    border-width: 1px;
    border-style: solid;
    border-color: #3a3d4a;
    border-radius: 4px;
    pointer-events: none;
}
"#;

static UA_TOOLTIP_STYLESHEET: LazyLock<Stylesheet> =
    LazyLock::new(|| crate::parser::parse_stylesheet(UA_TOOLTIP_CSS).expect("UA tooltip stylesheet must parse"));

/// The attribute that states the language of an element's content.
const LANG_ATTRIBUTE: &str = "lang";

/// The language a `lang` attribute states, or `None` for `lang=""`, which
/// says the language is unknown.
fn content_language(lang: &str) -> Option<Arc<str>> {
    let lang = lang.trim();
    (!lang.is_empty()).then(|| Arc::from(lang))
}

pub(crate) fn ua_stylesheets() -> [&'static Stylesheet; 2] {
    [&*UA_STYLESHEET, &*UA_CONTROL_DEFAULTS_STYLESHEET]
}

pub struct StyleResolver;

/// What a rule's conditions are answered against: the surface the document is
/// shown on, and the boxes inside it that a `@container` rule may ask about.
///
/// The two travel together because the cascade asks both before it matches a
/// selector, and neither is anything the cascade can know by itself. A caller
/// with no query containers passes [`StyleContext::on`], which answers no
/// container question and so drops every rule written under one.
#[derive(Clone, Copy)]
pub struct StyleContext<'a> {
    /// The surface the document is shown on.
    pub media: MediaEnvironment,
    /// The boxes a `@container` rule reads, found from the element being
    /// styled.
    pub containers: &'a dyn QueryContainers,
}

impl StyleContext<'_> {
    /// A surface with no query containers on it.
    pub fn on(media: MediaEnvironment) -> Self {
        StyleContext { media, containers: &() }
    }
}

/// One declaration that reached the cascade, with everything the cascade
/// orders it by. It borrows its specified value: the cascade decides which
/// declaration wins before any value is read, so a value that loses is never
/// copied and never read.
struct MatchedDeclaration<'a> {
    value: &'a SpecifiedValue,
    important: bool,
    specificity: u32,
    source_order: usize,
    origin: CascadeOrigin,
    replaceable_ua_control: bool,
}

impl MatchedDeclaration<'_> {
    /// What the cascade orders this declaration by, weakest first.
    fn weight(&self) -> (u8, u8, u32, usize) {
        let origin_rank = match (self.origin, self.important) {
            (CascadeOrigin::UserAgent, false) => 0,
            (CascadeOrigin::Author, false) => 1,
            (CascadeOrigin::Author, true) => 0,
            (CascadeOrigin::UserAgent, true) => 1,
        };
        (
            u8::from(self.important),
            origin_rank,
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
        let mut matched: Vec<MatchedDeclaration<'_>> = Vec::new();
        let mut order = 0usize;

        // Collect UA stylesheet matches first.
        Self::collect_matches(
            &UA_STYLESHEET,
            CascadeOrigin::UserAgent,
            false,
            dom,
            node_index,
            None,
            scope,
            &mut matched,
            &mut order,
        );
        Self::collect_matches(
            &UA_CONTROL_DEFAULTS_STYLESHEET,
            CascadeOrigin::UserAgent,
            true,
            dom,
            node_index,
            None,
            scope,
            &mut matched,
            &mut order,
        );

        // SVG presentation attributes sit at author origin with zero
        // specificity before any author stylesheet rule, so every CSS rule
        // (including `*`) overrides them while they beat UA rules and inheritance.
        for decl in &svg_pres_decls {
            matched.push(MatchedDeclaration {
                value: &decl.value,
                important: false,
                specificity: 0,
                source_order: order,
                origin: CascadeOrigin::Author,
                replaceable_ua_control: false,
            });
            order += 1;
        }

        // Then collect author stylesheet matches. A select's picker is also
        // reached by the `::picker(select)` rules its select matches, with the
        // picker's own state after the pseudo-element.
        let picker_owner = dom.select_picker_owner(node_index);
        for stylesheet in stylesheets {
            Self::collect_matches(
                stylesheet,
                CascadeOrigin::Author,
                false,
                dom,
                node_index,
                None,
                scope,
                &mut matched,
                &mut order,
            );
            if let Some(select) = picker_owner {
                Self::collect_matches(
                    stylesheet,
                    CascadeOrigin::Author,
                    false,
                    dom,
                    select,
                    Some((PseudoElement::Picker, dom.pseudo_state(node_index))),
                    scope,
                    &mut matched,
                    &mut order,
                );
            }
        }

        Self::collect_declarations(
            dom.inline_declarations(node_index),
            CascadeOrigin::Author,
            &mut matched,
            &mut order,
        );

        let container = scope.containers.query_container(node_index, None);
        let (mut style, diagnostics) = cascade_with_container(matched, parent_style, scope, container);
        if let Some(lang) = dom.attribute(node_index, LANG_ATTRIBUTE) {
            style.language = content_language(lang);
        }
        if let Some(parent) = parent_style
            && !stops_text_decoration_propagation(&style)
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
        let mut matched: Vec<MatchedDeclaration<'_>> = Vec::new();
        let mut order = 0usize;

        for stylesheet in stylesheets {
            Self::collect_matches(
                stylesheet,
                CascadeOrigin::Author,
                false,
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
        if matches!(slot, PseudoElement::Before | PseudoElement::After) && !stops_text_decoration_propagation(&style) {
            let has_own_line = !style.text_decoration_line.is_none();
            style.propagate_text_decoration_from(element_style, has_own_line);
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

    /// Resolve an element's `::-acacia-tooltip` hint box, layering any matching
    /// author rules over user-agent defaults and inheriting from `element_style`.
    pub fn resolve_tooltip(
        dom: &dyn DomAccess,
        node_index: u32,
        element_style: &ComputedStyle,
        stylesheets: &[Stylesheet],
        scope: StyleContext<'_>,
    ) -> ComputedStyle {
        let mut matched: Vec<MatchedDeclaration<'_>> = Vec::new();
        let mut order = 0usize;

        Self::collect_matches(
            &UA_TOOLTIP_STYLESHEET,
            CascadeOrigin::UserAgent,
            false,
            dom,
            node_index,
            Some((PseudoElement::Tooltip, PseudoState::empty())),
            scope,
            &mut matched,
            &mut order,
        );
        for stylesheet in stylesheets {
            Self::collect_matches(
                stylesheet,
                CascadeOrigin::Author,
                false,
                dom,
                node_index,
                Some((PseudoElement::Tooltip, PseudoState::empty())),
                scope,
                &mut matched,
                &mut order,
            );
        }
        let container = scope.containers.query_container(node_index, None);
        cascade_with_container(matched, Some(element_style), scope, container).0
    }

    /// Collect every declaration in one stylesheet that reaches what is being
    /// styled: the element itself when `slot` is `None`, and one of its
    /// pseudo-elements when it names one.
    #[allow(clippy::too_many_arguments)]
    fn collect_matches<'a>(
        stylesheet: &'a Stylesheet,
        origin: CascadeOrigin,
        replaceable_ua_control: bool,
        dom: &dyn DomAccess,
        node_index: u32,
        slot: Option<(PseudoElement, PseudoState)>,
        scope: StyleContext<'_>,
        matched: &mut Vec<MatchedDeclaration<'a>>,
        order: &mut usize,
    ) {
        for (rule_index, selector_index) in stylesheet.rules.candidates(dom, node_index) {
            let rule = &stylesheet.rules[rule_index];
            // A rule written under a condition reaches the cascade only while
            // that condition holds, so a block that is not in force matches
            // nothing rather than losing to something later.
            if !rule.applies_in(scope.media) || !rule.applies_to(scope.containers, node_index) {
                continue;
            }
            let selector = &rule.selectors[selector_index];
            let matched_here = selector
                .matches_pseudo(dom, node_index, slot)
                .then(|| selector.specificity());
            if let Some(spec) = matched_here {
                for declaration in &rule.declarations {
                    matched.push(MatchedDeclaration {
                        value: &declaration.value,
                        important: declaration.important,
                        specificity: spec,
                        source_order: *order,
                        origin,
                        replaceable_ua_control,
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
        origin: CascadeOrigin,
        matched: &mut Vec<MatchedDeclaration<'a>>,
        order: &mut usize,
    ) {
        for declaration in declarations {
            matched.push(MatchedDeclaration {
                value: &declaration.value,
                important: declaration.important,
                specificity: u32::MAX,
                source_order: *order,
                origin,
                replaceable_ua_control: false,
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

    let mut context = units::Context {
        font_size: style.font_size,
        root_font_size: match parent_style {
            Some(parent) => parent.root_font_size,
            None => units::INITIAL_FONT_SIZE,
        },
        viewport: scope.media.viewport,
        container,
        safe_area: scope.media.safe_area,
        keyboard_inset_bottom: scope.media.keyboard_inset_bottom,
    };
    let mut dependencies = units::Dependencies::default();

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
        if style.appearance == Appearance::None {
            matched.retain(|declaration| !declaration.replaceable_ua_control);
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

    // `em` is the element's own font size, so the winning `font-size` is
    // read first, against the font size the element inherited, and every
    // other declaration is read against what it settled on. `rem` is the
    // root's font size, which the root element settles for its whole
    // subtree; in the root's own `font-size` it is still the initial font
    // size, because that declaration is what decides it.
    let font_size = winners
        .iter()
        .copied()
        .find(|&index| matched[index].value.longhand() == Some(*FONT_SIZE));
    style.font_size = match font_size {
        Some(index) => {
            apply_declaration(
                matched[index].value,
                &environment,
                &context,
                &mut style,
                parent_style,
                &mut dependencies,
                &mut diagnostics,
            );
            style.font_size
        }
        None => style.font_size,
    };
    context.font_size = style.font_size;
    if parent_style.is_none() {
        style.root_font_size = style.font_size;
    }
    context.root_font_size = style.root_font_size;

    let color_winner = winners
        .iter()
        .copied()
        .find(|&index| matched[index].value.longhand() == Some(*COLOR));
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

    for &index in &winners {
        if Some(index) == font_size || Some(index) == color_winner {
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

fn stops_text_decoration_propagation(style: &ComputedStyle) -> bool {
    matches!(
        style.display,
        Display::InlineBlock | Display::InlineFlex | Display::InlineGrid | Display::InlineTable
    ) || style.float != Float::None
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
    dependencies: &mut units::Dependencies,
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

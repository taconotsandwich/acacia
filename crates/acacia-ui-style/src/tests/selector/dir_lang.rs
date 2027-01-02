//! `:dir()` (Selectors 4 §7.1, HTML "the directionality") and `:lang()`
//! (Selectors 4 §7.2, RFC 4647 §3.3.2 extended filtering).

use super::direction::{directionality, named_direction, participates_in_auto_directionality};
use super::language::{content_language, matches_language_range, stated_language};
use super::{DomAccess, SelectorMatch, match_selector_text, parse_selector_list};
use crate::cascade::{StyleContext, StyleResolver};
use crate::media::MediaEnvironment;
use crate::pseudo::PseudoState;
use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_text::Direction;

/// Elements with attributes, each stating outright the direction its text
/// would give it.
#[derive(Default)]
struct Tree {
    nodes: Vec<Node>,
}

struct Node {
    tag: &'static str,
    attributes: Vec<(&'static str, &'static str)>,
    parent: Option<Entity>,
    children: Vec<Entity>,
    text: Option<Direction>,
}

impl Tree {
    fn add(
        &mut self,
        parent: Option<Entity>,
        tag: &'static str,
        attributes: &[(&'static str, &'static str)],
    ) -> Entity {
        let node = Entity::new(self.nodes.len() as u32, 1);
        self.nodes.push(Node {
            tag,
            attributes: attributes.to_vec(),
            parent,
            children: Vec::new(),
            text: None,
        });
        if let Some(parent) = parent {
            self.nodes[parent.index() as usize].children.push(node);
        }
        node
    }

    fn holding(&mut self, node: Entity, text: Direction) {
        self.nodes[node.index() as usize].text = Some(text);
    }

    /// Whether `selector` matches `node`, and with what specificity.
    fn matched(&self, node: Entity, selector: &str) -> Option<[usize; 3]> {
        match_selector_text(self, node, selector)
            .unwrap_or_else(|_| panic!("`{selector}` parses"))
            .map(|SelectorMatch { specificity }| specificity)
    }
}

impl DomAccess for Tree {
    fn tag(&self, idx: Entity) -> &str {
        self.nodes[idx.index() as usize].tag
    }
    fn id(&self, _idx: Entity) -> Option<&str> {
        None
    }
    fn classes(&self, _idx: Entity) -> &[String] {
        &[]
    }
    fn pseudo_state(&self, _idx: Entity) -> PseudoState {
        PseudoState::empty()
    }
    fn parent_idx(&self, idx: Entity) -> Option<Entity> {
        self.nodes[idx.index() as usize].parent
    }
    fn child_count(&self, idx: Entity) -> usize {
        self.nodes[idx.index() as usize].children.len()
    }
    fn child_at(&self, idx: Entity, position: usize) -> Option<Entity> {
        self.nodes[idx.index() as usize].children.get(position).copied()
    }
    fn attribute(&self, idx: Entity, name: &str) -> Option<&str> {
        self.nodes[idx.index() as usize]
            .attributes
            .iter()
            .find(|(attribute, _)| attribute.eq_ignore_ascii_case(name))
            .map(|(_, value)| *value)
    }
    fn auto_directionality(&self, idx: Entity) -> Option<Direction> {
        self.nodes[idx.index() as usize].text
    }
}

fn direction_of(tree: &Tree, node: Entity) -> Direction {
    StyleResolver::resolve(tree, node, None, &[], StyleContext::on(MediaEnvironment::default())).direction
}

/// RFC 4647 §3.3.2: the primary subtags match or the range's is `*`; every
/// later subtag of the range is found in order, skipping over others but
/// never over a singleton; `*` later in the range matches anything.
#[test]
fn language_ranges_match_by_extended_filtering() {
    for (range, language, matches) in [
        ("en", "en", true),
        ("en", "en-US", true),
        ("en", "en-Latn-GB", true),
        ("EN", "en-us", true),
        ("en", "eng", false),
        ("en", "fr-en", false),
        ("en-US", "en", false),
        ("en-US", "en-us", true),
        ("de-DE", "de-Latn-DE", true),
        ("de-DE", "de-DE-x-goethe", true),
        ("de-DE", "de-x-DE", false),
        ("de-DE", "de-Deva", false),
        ("de-*-DE", "de-DE", true),
        ("*-CH", "de-CH", true),
        ("*-CH", "fr-Latn-ch", true),
        ("*-CH", "de", false),
        ("*", "zh-Hant", true),
        ("", "en", false),
    ] {
        assert_eq!(
            matches_language_range(Some(language), range),
            matches,
            "`{range}` against `{language}`"
        );
    }
}

/// `lang=""` says the language is unknown, which only `:lang("")` matches.
#[test]
fn the_unknown_language_matches_only_the_empty_range() {
    assert!(matches_language_range(None, ""));
    for range in ["*", "en", "*-CH"] {
        assert!(!matches_language_range(None, range), "{range}");
    }
    assert_eq!(stated_language(" tr "), Some("tr"));
    assert_eq!(stated_language(" "), None);
}

/// The nearest `lang` at or above an element states its language, and
/// `lang=""` ends the search unknown even under an ancestor that states one.
#[test]
fn the_content_language_is_the_nearest_lang_at_or_above() {
    let mut tree = Tree::default();
    let root = tree.add(None, "html", &[("lang", "en-GB")]);
    let body = tree.add(Some(root), "body", &[]);
    let unknown = tree.add(Some(body), "div", &[("lang", "")]);
    let inside = tree.add(Some(unknown), "span", &[]);
    let french = tree.add(Some(body), "p", &[("lang", " fr ")]);
    let unstated = tree.add(None, "div", &[]);
    assert_eq!(content_language(&tree, body), Some("en-GB"));
    assert_eq!(content_language(&tree, inside), None);
    assert_eq!(content_language(&tree, french), Some("fr"));
    assert_eq!(content_language(&tree, unstated), None);
}

/// `:lang()` matches the inherited language, through any of its ranges, and
/// counts as one pseudo-class.
#[test]
fn lang_matches_the_inherited_language_and_counts_one_pseudo_class() {
    let mut tree = Tree::default();
    let root = tree.add(None, "html", &[]);
    let swiss = tree.add(Some(root), "div", &[("lang", "de-CH")]);
    let word = tree.add(Some(swiss), "span", &[]);
    let unknown = tree.add(Some(root), "div", &[("lang", "")]);

    assert_eq!(tree.matched(word, ":lang(de)"), Some([0, 1, 0]));
    assert_eq!(tree.matched(word, "span:lang(fr, de)"), Some([0, 1, 1]));
    assert_eq!(tree.matched(word, r#":lang("*-CH")"#), Some([0, 1, 0]));
    assert_eq!(tree.matched(word, r":lang(\*-ch)"), Some([0, 1, 0]));
    assert_eq!(tree.matched(word, ":lang(fr)"), None);
    assert_eq!(tree.matched(word, r#":lang("")"#), None);
    assert_eq!(tree.matched(unknown, r#":lang("")"#), Some([0, 1, 0]));
    assert_eq!(tree.matched(unknown, r#":lang("*")"#), None);
    assert_eq!(
        tree.matched(root, r#":lang("")"#),
        Some([0, 1, 0]),
        "no lang anywhere is unknown"
    );
    assert_eq!(tree.matched(word, ":lang(de-CH) > span"), Some([0, 1, 1]));
}

/// `:lang()` takes a comma-separated list of identifiers or strings; an empty
/// list, a number or two ranges side by side is invalid.
#[test]
fn lang_parses_identifiers_and_strings_and_refuses_anything_else() {
    for valid in [":lang(en)", r#":lang("en-US", fr)"#, r#":LANG("")"#] {
        assert!(parse_selector_list(valid).is_ok(), "{valid}");
    }
    for invalid in [":lang()", ":lang(4)", ":lang(en US)", ":lang(en,)", "::before:lang(en)"] {
        assert!(parse_selector_list(invalid).is_err(), "{invalid}");
    }
}

/// The canonical text of each pseudo-class parses back to the same selector,
/// the empty range as a string and a wildcard escaped.
#[test]
fn dir_and_lang_write_canonical_text_that_parses_back() {
    for (source, canonical) in [
        (":DIR(RTL)", ":dir(rtl)"),
        (":dir(sideways)", ":dir(sideways)"),
        (r#":lang(en, "")"#, r#":lang(en, "")"#),
        (r#":lang("*-CH")"#, r":lang(\*-CH)"),
    ] {
        let selector = parse_selector_list(source).unwrap().remove(0);
        assert_eq!(selector.to_string(), canonical);
        assert_eq!(parse_selector_list(canonical).unwrap()[0], selector);
    }
}

/// HTML "the directionality": an element's own `dir` when it names a
/// direction, its parent's when it names none, and left to right at the root.
#[test]
fn an_element_takes_its_own_dir_else_its_parents_and_the_root_is_ltr() {
    let mut tree = Tree::default();
    let root = tree.add(None, "html", &[]);
    let rtl = tree.add(Some(root), "div", &[("dir", "RTL")]);
    let child = tree.add(Some(rtl), "p", &[]);
    let invalid = tree.add(Some(child), "span", &[("dir", "sideways")]);
    let ltr = tree.add(Some(rtl), "p", &[("dir", "ltr")]);
    assert_eq!(directionality(&tree, root), Direction::Ltr);
    assert_eq!(directionality(&tree, rtl), Direction::Rtl);
    assert_eq!(directionality(&tree, child), Direction::Rtl);
    assert_eq!(directionality(&tree, invalid), Direction::Rtl);
    assert_eq!(directionality(&tree, ltr), Direction::Ltr);
}

/// `dir=auto`, and a `bdi` whose `dir` names nothing, take the direction their
/// text gives, left to right when it gives none; neither looks at its parent.
#[test]
fn auto_and_bdi_take_the_direction_of_their_text() {
    let mut tree = Tree::default();
    let root = tree.add(None, "div", &[("dir", "rtl")]);
    let auto = tree.add(Some(root), "p", &[("dir", "Auto")]);
    let silent = tree.add(Some(root), "p", &[("dir", "auto")]);
    let isolate = tree.add(Some(root), "BDI", &[]);
    let stated = tree.add(Some(root), "bdi", &[("dir", "ltr")]);
    let invalid = tree.add(Some(root), "bdi", &[("dir", "sideways")]);
    let under = tree.add(Some(auto), "span", &[]);
    for node in [auto, isolate, stated, invalid] {
        tree.holding(node, Direction::Rtl);
    }

    assert_eq!(directionality(&tree, auto), Direction::Rtl);
    assert_eq!(
        directionality(&tree, under),
        Direction::Rtl,
        "inherited from the auto parent"
    );
    assert_eq!(
        directionality(&tree, silent),
        Direction::Ltr,
        "no strong text is ltr, not the parent's"
    );
    assert_eq!(directionality(&tree, isolate), Direction::Rtl);
    assert_eq!(directionality(&tree, stated), Direction::Ltr);
    assert_eq!(directionality(&tree, invalid), Direction::Rtl);
}

/// The text of a `bdi`, `script`, `style` or `textarea`, or of an element whose
/// `dir` states anything valid, never counts toward an element around it.
#[test]
fn only_elements_without_a_dir_state_and_outside_the_skipped_tags_participate() {
    let mut tree = Tree::default();
    let root = tree.add(None, "div", &[]);
    for (tag, attributes, participates) in [
        ("span", &[][..], true),
        ("span", &[("dir", "sideways")][..], true),
        ("span", &[("dir", "")][..], true),
        ("span", &[("dir", "LTR")][..], false),
        ("span", &[("dir", "rtl")][..], false),
        ("span", &[("dir", "auto")][..], false),
        ("bdi", &[][..], false),
        ("Script", &[][..], false),
        ("style", &[][..], false),
        ("textarea", &[][..], false),
        ("input", &[][..], true),
    ] {
        let node = tree.add(Some(root), tag, attributes);
        assert_eq!(
            participates_in_auto_directionality(&tree, node),
            participates,
            "<{tag} {attributes:?}>"
        );
    }
}

/// `:dir()` matches the directionality, not the attribute: the child of a
/// `dir=rtl` element is `:dir(rtl)` without a `dir` of its own. It counts as
/// one pseudo-class, and an identifier naming no direction is valid but
/// matches nothing.
#[test]
fn dir_matches_the_computed_directionality_not_the_attribute() {
    let mut tree = Tree::default();
    let root = tree.add(None, "html", &[]);
    let rtl = tree.add(Some(root), "div", &[("dir", "rtl")]);
    let child = tree.add(Some(rtl), "p", &[]);
    let auto = tree.add(Some(root), "p", &[("dir", "auto")]);
    tree.holding(auto, Direction::Rtl);

    assert_eq!(tree.matched(child, ":dir(rtl)"), Some([0, 1, 0]));
    assert_eq!(tree.matched(child, "p:dir(RTL)"), Some([0, 1, 1]));
    assert_eq!(tree.matched(child, "[dir=rtl]"), None);
    assert_eq!(tree.matched(child, ":dir(ltr)"), None);
    assert_eq!(tree.matched(root, ":dir(ltr)"), Some([0, 1, 0]));
    assert_eq!(tree.matched(auto, ":dir(rtl)"), Some([0, 1, 0]));
    assert_eq!(tree.matched(root, ":dir(sideways)"), None);
    assert_eq!(tree.matched(child, ":dir(sideways)"), None);
    assert_eq!(named_direction("ltr"), Some(Direction::Ltr));
    assert_eq!(named_direction("rtl"), Some(Direction::Rtl));
    assert_eq!(named_direction("auto"), None);
    for invalid in [
        ":dir()",
        r#":dir("rtl")"#,
        ":dir(ltr, rtl)",
        ":dir(ltr rtl)",
        "::after:dir(rtl)",
    ] {
        assert!(parse_selector_list(invalid).is_err(), "{invalid}");
    }
}

/// A rule reading `:dir()` or `:lang()` reads the `dir` or `lang` attribute,
/// so writing either restyles what the rule could match.
#[test]
fn dir_and_lang_read_their_attributes() {
    for (source, reads) in [(":dir(rtl)", "dir"), (":lang(en)", "lang"), (":not(:lang(en))", "lang")] {
        let selector = parse_selector_list(source).unwrap().remove(0);
        let mut names = Vec::new();
        selector.visit_attribute_reads(&mut |name| names.push(name.to_owned()));
        assert_eq!(names, [reads], "{source}");
    }
}

/// HTML §15.3.5: `direction` follows the directionality of an element with a
/// `dir` and of a `bdi`, so a `dir=auto` paragraph is laid out the way its
/// text reads and `:dir()` says the same; an author rule still wins.
#[test]
fn the_user_agent_sheet_sets_direction_from_the_directionality() {
    let mut tree = Tree::default();
    let root = tree.add(None, "div", &[("dir", "rtl")]);
    let auto = tree.add(Some(root), "p", &[("dir", "auto")]);
    let isolate = tree.add(Some(root), "bdi", &[]);
    let invalid = tree.add(Some(root), "p", &[("dir", "sideways")]);
    let plain = tree.add(Some(root), "p", &[]);
    tree.holding(auto, Direction::Rtl);
    tree.holding(isolate, Direction::Rtl);

    assert_eq!(direction_of(&tree, root), Direction::Rtl);
    assert_eq!(direction_of(&tree, auto), Direction::Rtl);
    assert_eq!(direction_of(&tree, isolate), Direction::Rtl);
    assert_eq!(
        direction_of(&tree, invalid),
        Direction::Rtl,
        "an invalid dir takes the parent's"
    );
    assert_eq!(
        direction_of(&tree, plain),
        Direction::Ltr,
        "no dir leaves direction to inheritance"
    );

    tree.holding(auto, Direction::Ltr);
    assert_eq!(direction_of(&tree, auto), Direction::Ltr);

    let sheet = crate::parse_stylesheet("p { direction: ltr; }").unwrap();
    let style = StyleResolver::resolve(
        &tree,
        invalid,
        None,
        &[sheet],
        StyleContext::on(MediaEnvironment::default()),
    );
    assert_eq!(style.direction, Direction::Ltr);
}

/// HTML §15.3.5: a telephone field reads left to right in a left-to-right
/// context even where an author made the text around it right to left.
#[test]
fn a_telephone_field_in_a_left_to_right_context_is_laid_out_left_to_right() {
    let mut tree = Tree::default();
    let root = tree.add(None, "div", &[]);
    let tel = tree.add(Some(root), "input", &[("type", "TEL")]);
    let text = tree.add(Some(root), "input", &[("type", "text")]);
    let rtl_context = tree.add(Some(root), "div", &[("dir", "rtl")]);
    let tel_in_rtl = tree.add(Some(rtl_context), "input", &[("type", "tel")]);
    let parent = crate::ComputedStyle {
        direction: Direction::Rtl,
        ..crate::ComputedStyle::default()
    };
    let inheriting = |node| {
        StyleResolver::resolve(
            &tree,
            node,
            Some(&parent),
            &[],
            StyleContext::on(MediaEnvironment::default()),
        )
        .direction
    };
    assert_eq!(inheriting(tel), Direction::Ltr);
    assert_eq!(inheriting(text), Direction::Rtl);
    assert_eq!(inheriting(tel_in_rtl), Direction::Rtl);
}

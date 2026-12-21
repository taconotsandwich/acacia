use crate::dom::DomTree;
use acacia_binary::typed_payload;
use acacia_core::Entity;
use acacia_ui_style::{CanonicalSelector, DomAccess, PseudoElement, parse_selector_list};

fn ent(index: u32) -> Entity {
    Entity::new(index, 1)
}

fn decoded(source: &str) -> CanonicalSelector {
    let selector = parse_selector_list(source).unwrap().remove(0);
    let bytes = typed_payload::encode("selector", &selector).unwrap();
    let restored = typed_payload::decode::<CanonicalSelector>("selector", &bytes).unwrap();
    assert_eq!(selector, restored);
    assert_eq!(parse_selector_list(&restored.to_string()).unwrap()[0], restored);
    restored
}

#[test]
fn serialized_selectors_match_structure_attributes_and_negation() {
    let mut tree = DomTree::new();
    let list = tree.add_node(tree.root, "ul");
    tree.node_mut(list).id = Some("items".to_owned());
    let first = tree.add_node(list, "li");
    tree.node_mut(first).classes.push("disabled".to_owned());
    tree.add_text(list, "text does not count as a sibling");
    let second = tree.add_node(list, "li");
    tree.node_mut(second).attributes = vec![("data-name".to_owned(), "Hello WORLD".to_owned())];
    let label = tree.add_node(second, "label");
    tree.add_text(label, "content");
    let third = tree.add_node(list, "li");
    for source in [
        "#items > li:nth-child(2)",
        "li.disabled + li",
        "li.disabled ~ li",
        "li:nth-last-child(2)",
        "li:nth-of-type(2)",
        "li:not(.disabled):not(:empty)",
        "[data-name$='world' i]",
        "[data-name~='WORLD']",
        "[data-name^='Hello']",
        "[data-name*='lo W']",
        "[data-name='Hello WORLD' s]",
    ] {
        let selector = decoded(source);
        assert!(selector.matches(&tree, ent(second)), "{source}");
        assert!(!selector.matches(&tree, ent(first)), "{source}");
    }
    assert!(decoded("li:nth-child(-n+2)").matches(&tree, ent(second)));
    assert!(decoded("ul > *|li").matches(&tree, ent(first)));
    assert!(!decoded("li:nth-child(-n+2)").matches(&tree, ent(third)));
    assert!(decoded("li > label:only-child").matches(&tree, ent(label)));
    assert!(!decoded("[data-name$='world' s]").matches(&tree, ent(second)));
    assert!(!decoded("[data-name*='']").matches(&tree, ent(second)));
    assert_eq!(tree.query_selector("ul > li:nth-child(2) > label"), Some(label));
    assert_eq!(tree.child_count(ent(list)), 3);
    assert!(decoded(":scope > li:not(:scope)").matches_in(&tree, ent(second), ent(list)));
    assert!(!decoded(":scope > li").matches_in(&tree, ent(second), ent(second)));
}

#[test]
fn custom_states_serialize_names_and_pseudo_targets_keep_specificity() {
    let selector = parse_selector_list(".panel:not(:state(closed))::before")
        .unwrap()
        .remove(0);
    let bytes = typed_payload::encode("selector", &selector).unwrap();
    assert!(
        bytes.windows(6).any(|part| part == b"closed"),
        "state IDs are process-local; artifacts carry names"
    );
    let restored = typed_payload::decode::<CanonicalSelector>("selector", &bytes).unwrap();
    assert_eq!(restored.pseudo_element(), Some(PseudoElement::Before));
    assert_eq!(restored.specificity(), [0, 2, 1]);
    assert!(!restored.matches(&DomTree::new(), ent(0)));
    assert_eq!(decoded("#target:not(.a, #b)").specificity(), [2, 0, 0]);
    assert_eq!(decoded("*|*").specificity(), [0; 3]);
    assert_eq!(decoded(":is(#a, .b)").specificity(), [1, 0, 0]);
    assert_eq!(decoded(":where(#a, .b)").specificity(), [0; 3]);
    assert_eq!(decoded("li:nth-child(2n of .item)").specificity(), [0, 2, 1]);
    assert_eq!(decoded("ul:has(> li)").specificity(), [0, 0, 2]);
    assert_eq!(
        decoded("input::placeholder").pseudo_element(),
        Some(PseudoElement::Placeholder)
    );
    assert_eq!(
        decoded("dialog::backdrop").pseudo_element(),
        Some(PseudoElement::Backdrop)
    );
    let stateful = decoded("dialog::backdrop:hover:active");
    assert_eq!(stateful.pseudo_element(), Some(PseudoElement::Backdrop));
    let picker = decoded("select:open::picker(select):not(:popover-open)");
    assert_eq!(picker.pseudo_element(), Some(PseudoElement::Picker));
    assert_eq!(picker.specificity(), [0, 2, 2]);
    assert_eq!(stateful.specificity(), [0, 2, 2]);
}

#[test]
fn form_state_pseudo_classes_match_on_dom_tree() {
    let mut tree = DomTree::new();
    let fieldset = tree.add_node(tree.root, "fieldset");
    tree.node_mut(fieldset)
        .attributes
        .push(("disabled".into(), String::new()));
    let btn_disabled = tree.add_node(fieldset, "button");
    let text_input = tree.add_node(tree.root, "input");
    tree.node_mut(text_input)
        .attributes
        .push(("type".into(), "text".into()));
    let num_input = tree.add_node(tree.root, "input");
    tree.node_mut(num_input).attributes.extend([
        ("type".into(), "number".into()),
        ("min".into(), "0".into()),
        ("max".into(), "10".into()),
        ("value".into(), "15".into()),
    ]);
    let checkbox = tree.add_node(tree.root, "input");
    tree.node_mut(checkbox)
        .attributes
        .extend([("type".into(), "checkbox".into()), ("checked".into(), String::new())]);

    assert!(decoded("button:disabled").matches(&tree, ent(btn_disabled)));
    assert!(!decoded("button:enabled").matches(&tree, ent(btn_disabled)));
    assert!(decoded("input:read-write").matches(&tree, ent(text_input)));
    assert!(decoded("fieldset:read-only").matches(&tree, ent(fieldset)));
    assert!(decoded("input:out-of-range").matches(&tree, ent(num_input)));
    assert!(!decoded("input:in-range").matches(&tree, ent(num_input)));
    assert!(decoded("input:enabled:default").matches(&tree, ent(checkbox)));

    let details_open = tree.add_node(tree.root, "details");
    tree.node_mut(details_open)
        .attributes
        .push(("open".into(), String::new()));
    let popover_div = tree.add_node(tree.root, "div");
    tree.node_mut(popover_div)
        .attributes
        .extend([("popover".into(), "auto".into()), ("open".into(), "true".into())]);
    assert!(decoded("details:open").matches(&tree, ent(details_open)));
    assert!(!decoded("div:popover-open").matches(&tree, ent(popover_div)));
    assert!(!decoded("dialog:modal").matches(&tree, ent(details_open)));
}

#[test]
fn a_select_picker_answers_to_its_select() {
    let mut tree = DomTree::new();
    let select = tree.add_node(tree.root, "select");
    let picker = tree.add_node(select, "menu");
    tree.node_mut(picker).is_select_picker = true;
    let menu = tree.add_node(tree.root, "menu");
    assert_eq!(tree.select_picker_owner(ent(picker)), Some(ent(select)));
    assert_eq!(tree.select_picker_owner(ent(menu)), None);
    assert_eq!(tree.select_picker_owner(ent(select)), None);
    assert_eq!(
        decoded("select::picker(select)").pseudo_element(),
        Some(PseudoElement::Picker)
    );
}

/// `:dir()` and `:lang()` keep their arguments through the compiled form,
/// matching the directionality and content language the element inherits.
#[test]
fn dir_and_lang_keep_what_they_match_through_the_compiled_form() {
    let mut tree = DomTree::new();
    let section = tree.add_node(tree.root, "section");
    tree.node_mut(section)
        .attributes
        .extend([("dir".into(), "rtl".into()), ("lang".into(), "de-CH".into())]);
    let paragraph = tree.add_node(section, "p");
    for source in [":dir(rtl)", "p:lang(de)", r#":lang(fr, "*-CH")"#] {
        let selector = decoded(source);
        assert!(selector.matches(&tree, ent(paragraph)), "{source}");
        assert_eq!(selector.specificity()[1], 1, "{source}");
    }
    for source in [":dir(ltr)", r#":lang("")"#, ":lang(fr)"] {
        assert!(!decoded(source).matches(&tree, ent(paragraph)), "{source}");
    }
}

use std::collections::{BTreeSet, HashMap};

use acacia_api_desc::DescriptorKey;
use acacia_ui_api::UiAuthoringFragment;
use acacia_ui_compiler::assemble_authoring_manifest;
use acacia_ui_style::property::registry::{longhands, shorthand_css_names};

use super::*;
use crate::docs::{SITE_ROOT, pages};

// These read their names from the manifest and the registry, or make up a package
// of their own: renaming something in the engine must never fail a docs test.

fn engine_manifest() -> UiAuthoringManifest {
    acacia_ui_authoring::ui_authoring_manifest().unwrap()
}

/// The manifest with a package no engine crate knows about.
fn with_gizmo_package() -> UiAuthoringManifest {
    let package = UiAuthoringFragment::new(DescriptorKey::new("gizmo-package").unwrap(), 1)
        .with_runtime_extension(DescriptorKey::new("gizmo-package.ui").unwrap())
        .package_entry(Kind::Element, "gizmo", "gizmo_ui")
        .unwrap()
        .package_entry(Kind::Attribute, "gizmo", "gizmo_ui")
        .unwrap()
        .package_entry(Kind::Selector, "gizmo", "gizmo_ui")
        .unwrap();
    assemble_authoring_manifest(&[package]).unwrap()
}

fn pages_by_key(entries: &[Entry]) -> HashMap<(&str, &str), &Entry> {
    entries
        .iter()
        .map(|entry| ((entry.kind.as_str(), entry.name.as_str()), entry))
        .collect()
}

/// The pages a page's doc text links to.
fn linked_pages(entry: &Entry) -> Vec<String> {
    let opening = format!("]({SITE_ROOT}");
    entry
        .content
        .docs
        .split(&opening)
        .skip(1)
        .map(|rest| {
            let link = rest.split(')').next().unwrap();
            format!("{}.md", link.strip_suffix(".html").unwrap())
        })
        .collect()
}

fn page(entries: &[Entry], kind: Kind, name: &str) -> String {
    pages_by_key(entries)[&(kind.as_str(), name)].page.clone()
}

#[test]
fn every_entry_but_a_keyword_has_one_page() {
    let manifest = engine_manifest();
    let entries = entries_from(&manifest);
    let expected = manifest
        .entries()
        .iter()
        .filter(|entry| entry.kind() != Kind::Keyword)
        .count();
    let pages: BTreeSet<&str> = entries.iter().map(|entry| entry.page.as_str()).collect();
    assert_eq!(entries.len(), expected);
    assert_eq!(pages.len(), expected);
    assert!(entries.iter().all(|entry| entry.kind != "keyword"));
}

#[test]
fn a_package_has_pages_with_no_edit_here() {
    let entries = entries_from(&with_gizmo_package());
    let pages = pages_by_key(&entries);
    let element = pages[&("element", "gizmo")];
    assert_eq!(element.language, Language::Html);
    assert_eq!(element.group, "gizmo-ui");
    assert_eq!(element.page, "api/html/gizmo-ui/element.gizmo.md");
    assert_eq!(element.path, "<gizmo>");
    assert!(element.content.docs.contains("`gizmo-package`"));
    assert!(element.content.docs.contains("`gizmo-package.ui`"));
}

#[test]
fn a_selector_with_no_syntax_row_still_has_a_page() {
    let entries = entries_from(&with_gizmo_package());
    let selector = pages_by_key(&entries)[&("selector", "gizmo")];
    assert_eq!(selector.language, Language::Css);
    assert_eq!(selector.content.signature, "");
}

#[test]
fn names_shared_across_kinds_keep_their_own_pages() {
    let source = tempfile::tempdir().unwrap();
    pages::write_site(source.path(), entries_from(&with_gizmo_package())).unwrap();
    for page in [
        "api/html/gizmo-ui/element.gizmo.md",
        "api/html/gizmo-ui/attribute.gizmo.md",
        "api/css/gizmo-ui/selector.gizmo.md",
    ] {
        assert!(source.path().join(page).is_file(), "{page}");
    }
}

#[test]
fn every_link_lands_on_a_page_of_the_same_run() {
    let entries = entries_from(&engine_manifest());
    let pages: BTreeSet<&str> = entries.iter().map(|entry| entry.page.as_str()).collect();
    let links: Vec<String> = entries.iter().flat_map(linked_pages).collect();
    assert!(!links.is_empty());
    for link in &links {
        assert!(pages.contains(link.as_str()), "{link}");
    }
}

#[test]
fn a_tag_with_no_closing_form_is_written_without_one() {
    for entry in entries_from(&engine_manifest())
        .iter()
        .filter(|entry| entry.kind == "element")
    {
        let closing = format!("</{}>", entry.name);
        assert_eq!(
            entry.content.signature.ends_with(&closing),
            !authored_element_is_void(&entry.name),
            "{}",
            entry.name
        );
    }
}

#[test]
fn only_a_tag_that_mounts_lists_bindings() {
    let entries = entries_from(&engine_manifest());
    let elements = entries.iter().filter(|entry| entry.kind == "element");
    let (with, without): (Vec<&Entry>, Vec<&Entry>) =
        elements.partition(|entry| entry.content.docs.contains("# Bindings"));
    assert!(!with.is_empty() && !without.is_empty());
    for entry in with {
        assert_eq!(authored_element_role(&entry.name), UiAuthoredElementRole::Mounted);
    }
}

#[test]
fn an_element_and_its_bindings_link_both_ways() {
    let entries = entries_from(&engine_manifest());
    for element in entries.iter().filter(|entry| entry.kind == "element") {
        for (_, spelling) in binding_attributes() {
            let attribute = page(&entries, Kind::Attribute, spelling);
            let attribute_entry = entries.iter().find(|entry| entry.page == attribute).unwrap();
            assert_eq!(
                linked_pages(element).contains(&attribute),
                linked_pages(attribute_entry).contains(&element.page),
                "{} and {}",
                element.name,
                spelling
            );
        }
    }
}

#[test]
fn a_binding_says_what_selection_it_needs() {
    let entries = entries_from(&engine_manifest());
    let pages = pages_by_key(&entries);
    for (target, attribute) in binding_attributes() {
        let docs = &pages[&("attribute", attribute)].content.docs;
        assert!(docs.contains("**Binding:**"));
        assert_eq!(
            docs.contains(SELECTION_MODE_ATTRIBUTE),
            binding_selection_mode(target) != UiSelectionMode::None,
            "{attribute}"
        );
    }
}

#[test]
fn a_longhand_states_what_the_registry_says() {
    let entries = entries_from(&engine_manifest());
    let pages = pages_by_key(&entries);
    for descriptor in longhands() {
        let content = &pages[&("property", descriptor.name())].content;
        assert_eq!(
            content.signature,
            format!("{}: {};", descriptor.name(), descriptor.initial())
        );
        assert_eq!(content.lists[0].names, descriptor.keywords());
        assert!(
            content
                .docs
                .contains(&format!("**Initial:** `{}`", descriptor.initial()))
        );
    }
}

#[test]
fn a_shorthand_and_its_longhands_link_both_ways() {
    let entries = entries_from(&engine_manifest());
    let pages = pages_by_key(&entries);
    for name in shorthand_css_names() {
        let shorthand = pages[&("shorthand", name)];
        let longhands: Vec<&str> = longhands_of(name).collect();
        assert!(!longhands.is_empty(), "{name}");
        for longhand in longhands {
            let longhand = pages[&("property", longhand)];
            assert!(linked_pages(shorthand).contains(&longhand.page));
            assert!(linked_pages(longhand).contains(&shorthand.page));
        }
    }
}

#[test]
fn damage_reads_as_words() {
    assert_eq!(damage_text(UiDamage::NONE), "nothing");
    assert_eq!(damage_text(UiDamage::LAYOUT | UiDamage::PAINT), "layout, paint");
}

#[test]
fn universal_selector_renders_wildcard_syntax() {
    assert_eq!(selector_syntax("universal"), "*");
}

#[test]
fn style_binding_attribute_has_syntax_example_and_links_mounted_elements() {
    let entries = entries_from(&engine_manifest());
    let pages = pages_by_key(&entries);
    let style_binding = pages[&("attribute", BIND_STYLE_ATTRIBUTE)];
    assert!(style_binding.content.signature.contains(BIND_STYLE_ATTRIBUTE));
    assert!(style_binding.content.docs.contains("**Binding:** Yes"));
    assert!(style_binding.content.docs.contains("**Example:**"));
    let div = pages[&("element", "div")];
    assert!(linked_pages(div).contains(&style_binding.page));
    assert!(linked_pages(style_binding).contains(&div.page));
}

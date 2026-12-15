//! The UI system's authoring manifest, turned into pages. The compiler checks every
//! document against this manifest, so a page here is something an author may write,
//! and what a selected package adds arrives the same way as the engine's own.
//!
//! The engine holds no prose for these names, so a page states what the engine can
//! answer about one: what it does, and which other names it goes with.

use acacia_ui_api::{
    SELECTION_MODE_ATTRIBUTE, UiAuthoringEntry, UiAuthoringEntryKind as Kind, UiAuthoringManifest,
    UiAuthoringObligation, UiSelectionMode,
};
use acacia_ui_core::authoring::BIND_STYLE_ATTRIBUTE;
use acacia_ui_core::compiled::{CompiledBindingSurface, binding_attributes, binding_selection_mode, bound_property};
use acacia_ui_core::{UIAuthoredElementRole, authored_element_is_void, authored_element_role};
use acacia_ui_style::property::registry::{
    UIDamage, UIPropertyDescriptor, descriptor_by_name, longhand_css_name, shorthand_longhands,
};

use super::{Content, Entry, Language, NameList, site_link};

/// The pages for what a document is compiled against with the packages this crate's
/// features select: `just docs` selects every package `acacia-ui-authoring` has a
/// fragment for, the same as a default build.
pub(super) fn entries() -> Result<Vec<Entry>, String> {
    #[cfg(feature = "acacia-vfx")]
    acacia_ui_authoring::register_ui_authoring_fragment(acacia_vfx::unstable::ui::vfx_authoring_fragment);
    #[cfg(feature = "acacia-video")]
    acacia_ui_authoring::register_ui_authoring_fragment(acacia_video::video_authoring_fragment);
    let manifest =
        acacia_ui_authoring::ui_authoring_manifest().map_err(|error| format!("UI authoring manifest: {error}"))?;
    Ok(entries_from(&manifest))
}

fn entries_from(manifest: &UiAuthoringManifest) -> Vec<Entry> {
    manifest
        .entries()
        .iter()
        .filter_map(|entry| page_entry(manifest, entry))
        .collect()
}

/// `None` for a keyword, which the properties taking it list on their pages.
const fn language(kind: Kind) -> Option<Language> {
    match kind {
        Kind::Element | Kind::Attribute => Some(Language::Html),
        Kind::Property | Kind::Shorthand | Kind::Selector | Kind::PseudoClass | Kind::PseudoElement => {
            Some(Language::Css)
        }
        Kind::Keyword => None,
    }
}

/// Every entry names the coverage that owes it, which also says what part of the
/// surface it belongs to.
fn group(entry: &UiAuthoringEntry) -> String {
    let coverage = entry.obligation().coverage();
    coverage.strip_prefix("ui_").unwrap_or(coverage).replace('_', "-")
}

/// The kind is in the file name so `<label>` and the `label` attribute stay apart.
fn page_of(entry: &UiAuthoringEntry) -> Option<String> {
    let kind = entry.kind();
    Some(format!(
        "api/{}/{}/{kind}.{}.md",
        language(kind)?.folder(),
        group(entry),
        entry.name()
    ))
}

fn page_entry(manifest: &UiAuthoringManifest, entry: &UiAuthoringEntry) -> Option<Entry> {
    let kind = entry.kind();
    Some(Entry {
        language: language(kind)?,
        group: group(entry),
        name: entry.name().to_string(),
        kind: kind.as_str().to_string(),
        path: written_form(kind, entry.name()),
        page: page_of(entry)?,
        content: content(manifest, entry),
    })
}

/// A name the way an author writes it.
fn written_form(kind: Kind, name: &str) -> String {
    match kind {
        Kind::Element => format!("<{name}>"),
        Kind::PseudoClass => format!(":{name}"),
        Kind::PseudoElement => format!("::{name}"),
        _ => name.to_string(),
    }
}

fn signature(kind: Kind, name: &str) -> String {
    match kind {
        Kind::Element if authored_element_is_void(name) => format!("<{name}>"),
        Kind::Element => format!("<{name}></{name}>"),
        Kind::Attribute if name == BIND_STYLE_ATTRIBUTE => {
            format!(r#"style="--value: 0" {BIND_STYLE_ATTRIBUTE}="--value: slot""#)
        }
        Kind::Property => {
            descriptor_by_name(name).map_or_else(String::new, |descriptor| format!("{name}: {};", descriptor.initial()))
        }
        Kind::Selector => selector_syntax(name).to_string(),
        Kind::PseudoClass | Kind::PseudoElement => written_form(kind, name),
        _ => String::new(),
    }
}

/// A construct with no row here still has a page, just with no example on it.
fn selector_syntax(name: &str) -> &'static str {
    match name {
        "type" => "div",
        "class" => ".name",
        "id" => "#name",
        "universal" => "*",
        "attribute" => "[name=value]",
        "descendant" => "a b",
        "child" => "a > b",
        _ => "",
    }
}

/// What a page says beneath its signature.
#[derive(Default)]
struct Body {
    facts: Vec<(&'static str, String)>,
    links: Vec<(&'static str, Vec<String>)>,
    keywords: Vec<String>,
}

fn content(manifest: &UiAuthoringManifest, entry: &UiAuthoringEntry) -> Content {
    let name = entry.name();
    let mut body = match entry.kind() {
        Kind::Element => element_body(manifest, name),
        Kind::Attribute => attribute_body(manifest, name),
        Kind::Property => descriptor_by_name(name)
            .map(|descriptor| property_body(manifest, descriptor))
            .unwrap_or_default(),
        Kind::Shorthand => shorthand_body(manifest, name),
        _ => Body::default(),
    };
    body.facts.extend(package_facts(manifest, entry));
    Content {
        signature: signature(entry.kind(), name),
        docs: docs_text(&body),
        sections: Vec::new(),
        lists: vec![NameList {
            heading: "Keywords".to_string(),
            names: body.keywords,
        }],
    }
}

fn docs_text(body: &Body) -> String {
    let facts: Vec<String> = body
        .facts
        .iter()
        .map(|(label, value)| format!("- **{label}:** {value}"))
        .collect();
    let mut parts = Vec::new();
    if !facts.is_empty() {
        parts.push(facts.join("\n"));
    }
    for (heading, links) in body.links.iter().filter(|(_, links)| !links.is_empty()) {
        parts.push(format!("# {heading}\n\n{}", links.join(", ")));
    }
    parts.join("\n\n")
}

/// A link to another name's page. A name with no page shows as code, never as a
/// dead link.
fn link(manifest: &UiAuthoringManifest, kind: Kind, name: &str) -> String {
    let written = written_form(kind, name);
    match manifest.entry(kind, name).and_then(page_of) {
        Some(page) => format!("[`{written}`]({})", site_link(&page, None)),
        None => format!("`{written}`"),
    }
}

fn package_facts(manifest: &UiAuthoringManifest, entry: &UiAuthoringEntry) -> Vec<(&'static str, String)> {
    let UiAuthoringObligation::Package { owner, .. } = entry.obligation() else {
        return Vec::new();
    };
    let mut facts = vec![("Package", format!("`{}`", owner.as_str()))];
    let extension = manifest.package(owner).and_then(|package| package.runtime_extension());
    if let Some(extension) = extension {
        facts.push(("Runtime extension", format!("`{}`", extension.as_str())));
    }
    facts
}

/// The bindings `tag` accepts before anything else is authored on it. A binding's
/// kind can still depend on a `type`, and selection can depend on `aria-multiselectable` or `multiple`,
/// so what this answers is the name alone. A tag that never mounts has nothing for
/// a binding to drive. Each is answered as the attribute that declares it.
fn bindings_on(tag: &str) -> impl Iterator<Item = &'static str> + '_ {
    let mounts = authored_element_role(tag) == UIAuthoredElementRole::Mounted;
    let surface = CompiledBindingSurface {
        tag,
        input_type: None,
        selection_mode: UiSelectionMode::for_element(tag, None, None),
    };
    binding_attributes()
        .filter(move |(target, _)| mounts && surface.kind_of(*target).is_some())
        .map(|(_, attribute)| attribute)
        .chain(mounts.then_some(BIND_STYLE_ATTRIBUTE))
}

fn element_body(manifest: &UiAuthoringManifest, tag: &str) -> Body {
    let role = match authored_element_role(tag) {
        UIAuthoredElementRole::Document => {
            "The document's own frame: read for structure and stylesheets, never mounted."
        }
        UIAuthoredElementRole::Definition => "A compiler definition: expanded away before a runtime sees it.",
        UIAuthoredElementRole::Mounted => "An element that mounts.",
    };
    let bindings = bindings_on(tag)
        .map(|attribute| link(manifest, Kind::Attribute, attribute))
        .collect();
    Body {
        facts: vec![("Role", role.to_string())],
        links: vec![("Bindings", bindings)],
        ..Body::default()
    }
}

fn attribute_body(manifest: &UiAuthoringManifest, name: &str) -> Body {
    let mut facts = Vec::new();
    if name == BIND_STYLE_ATTRIBUTE {
        facts.push(("Binding", "Yes".to_string()));
        facts.push((
            "Example",
            format!(
                "`<div style=\"--depth: 0\" {BIND_STYLE_ATTRIBUTE}=\"--depth: $item.depth\"></div>` \
                 (numeric slot outside a `<template>`, `;`-separated entries)"
            ),
        ));
    } else if let Some(target) = bound_property(name) {
        facts.push(("Binding", "Yes".to_string()));
        if let Some(mode) = binding_selection_mode(target).authored() {
            let needs = format!("`{SELECTION_MODE_ATTRIBUTE}=\"{mode}\"`, unless listed below");
            facts.push(("Needs", needs));
        }
    } else {
        return Body::default();
    }
    let elements = manifest
        .entries()
        .iter()
        .filter(|entry| entry.kind() == Kind::Element)
        .filter(|entry| bindings_on(entry.name()).any(|bound| bound == name))
        .map(|entry| link(manifest, Kind::Element, entry.name()))
        .collect();
    Body {
        facts,
        links: vec![("Accepted on", elements)],
        ..Body::default()
    }
}

fn property_body(manifest: &UiAuthoringManifest, descriptor: &UIPropertyDescriptor) -> Body {
    let kinds: Vec<String> = descriptor
        .value_kinds()
        .iter()
        .map(|kind| format!("{kind:?}"))
        .collect();
    let mut facts = vec![
        ("Initial", format!("`{}`", descriptor.initial())),
        (
            "Inherited",
            if descriptor.is_inherited() { "Yes" } else { "No" }.to_string(),
        ),
        (
            "Animates as",
            format!("{:?}", descriptor.interpolation()).to_lowercase(),
        ),
        ("A change redoes", damage_text(descriptor.damage())),
    ];
    if !kinds.is_empty() {
        facts.push(("Value kinds", kinds.join(", ")));
    }
    Body {
        facts,
        links: vec![("Set by", shorthands_setting(manifest, descriptor.name()))],
        keywords: descriptor.keywords().iter().map(ToString::to_string).collect(),
    }
}

fn damage_text(damage: UIDamage) -> String {
    if damage == UIDamage::NONE {
        return "nothing".to_string();
    }
    let names: Vec<String> = damage.iter_names().map(|(name, _)| name.to_lowercase()).collect();
    names.join(", ")
}

fn longhands_of(shorthand: &str) -> impl Iterator<Item = &'static str> + use<> {
    shorthand_longhands(shorthand).into_iter().filter_map(longhand_css_name)
}

fn shorthands_setting(manifest: &UiAuthoringManifest, longhand: &str) -> Vec<String> {
    manifest
        .entries()
        .iter()
        .filter(|entry| entry.kind() == Kind::Shorthand)
        .filter(|entry| longhands_of(entry.name()).any(|name| name == longhand))
        .map(|entry| link(manifest, Kind::Shorthand, entry.name()))
        .collect()
}

fn shorthand_body(manifest: &UiAuthoringManifest, name: &str) -> Body {
    let longhands = longhands_of(name)
        .map(|longhand| link(manifest, Kind::Property, longhand))
        .collect();
    Body {
        links: vec![("Sets", longhands)],
        ..Body::default()
    }
}

#[cfg(test)]
#[path = "../tests/docs/ui/mod.rs"]
mod tests;

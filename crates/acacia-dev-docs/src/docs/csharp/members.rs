//! DocFX's YAML, turned into pages. A doc link can point at a member of any page,
//! so every page's anchors are known before any doc text is written.

use std::collections::HashMap;

use super::model::{Item, ItemKind, Parameter, TypeFile};
use crate::docs::{site_link, Anchors, Content, Entry, Language, Member, NameList, Section};

/// Public only because the source generator, the Weaver and the native layer reach
/// them. A name missing here costs one extra page.
const INTERNAL_TYPES: &[&str] = &[
    "AcaciaWovenFieldsAttribute",
    "DataRegistration",
    "FfiTypes",
    "LayoutAssertions",
    "LayoutHashes",
    "NativeMethods",
    "ScriptFactory",
    "ScriptRegistration",
    "StatusCode",
];

/// The one `Ffi` type scripts use.
const PUBLIC_FFI_TYPE: &str = "FfiRenderMode";

/// Members no caller uses: the hook the Weaver overrides on each script, and what
/// the compiler adds to each record.
const HIDDEN_MEMBERS: [&str; 4] = [
    "WovenScriptLayoutId",
    "get_WovenScriptLayoutId",
    "EqualityContract",
    "PrintMembers",
];

/// The Weaver's record of a script's fields, which means nothing to a reader.
const WEAVER_ATTRIBUTE: &str = "[AcaciaWovenFields(";

/// A type page's sections in page order, and the start of their anchors.
const SECTIONS: [(&str, &str); 7] = [
    ("Constructors", "ctor"),
    ("Values", "value"),
    ("Fields", "field"),
    ("Properties", "prop"),
    ("Events", "event"),
    ("Methods", "method"),
    ("Operators", "op"),
];

/// An index into `SECTIONS`. A delegate has none, because the compiler writes the
/// same members for each one and its signature already says it all.
const fn section(owner: ItemKind, member: ItemKind) -> Option<usize> {
    match (owner, member) {
        (ItemKind::Delegate, _) => None,
        (_, ItemKind::Constructor) => Some(0),
        (ItemKind::Enum, ItemKind::Field) => Some(1),
        (_, ItemKind::Field) => Some(2),
        (_, ItemKind::Property) => Some(3),
        (_, ItemKind::Event) => Some(4),
        (_, ItemKind::Method) => Some(5),
        (_, ItemKind::Operator) => Some(6),
        _ => None,
    }
}

struct PlannedMember {
    item: Item,
    section: usize,
    anchor: String,
}

struct TypePage {
    owner: Item,
    entry: Entry,
    members: Vec<PlannedMember>,
}

pub(super) fn entries(files: Vec<TypeFile>) -> Vec<Entry> {
    let mut links = Links::default();
    let mut pages = Vec::new();
    for file in files {
        let TypeFile { items, references } = file;
        if let Some(page) = plan_page(items) {
            links.add_page(&page);
            links.names.extend(
                references
                    .into_iter()
                    .filter_map(|reference| Some((reference.uid, reference.name?))),
            );
            pages.push(page);
        }
    }
    pages
        .into_iter()
        .map(|page| written_page(page, &links))
        .collect()
}

/// `None` for a namespace's file and for an internal type.
fn plan_page(items: Vec<Item>) -> Option<TypePage> {
    let mut items = items.into_iter();
    let owner = items.next()?;
    if owner.kind == ItemKind::Namespace || is_internal(metadata_name(&owner)) {
        return None;
    }
    let mut anchors = Anchors::default();
    let members = items
        .filter_map(|item| {
            // An id carries its parameters, which only overloads differ by.
            let name = item.id.split('(').next().unwrap_or(&item.id);
            if HIDDEN_MEMBERS.contains(&name) {
                return None;
            }
            let section = section(owner.kind, item.kind)?;
            let anchor = anchors.next(SECTIONS[section].1, name);
            Some(PlannedMember {
                item,
                section,
                anchor,
            })
        })
        .collect();
    Some(TypePage {
        entry: entry(&owner),
        owner,
        members,
    })
}

/// A type's id without its namespace, such as `Outer`1.Inner`.
fn metadata_name(owner: &Item) -> &str {
    without_namespace(&owner.uid, owner)
}

fn without_namespace<'a>(name: &'a str, owner: &Item) -> &'a str {
    owner
        .namespace
        .as_deref()
        .and_then(|namespace| name.strip_prefix(namespace)?.strip_prefix('.'))
        .unwrap_or(name)
}

/// A type nested in an internal one is internal too.
fn is_internal(name: &str) -> bool {
    name.split('.').any(|part| {
        let part = part.split('`').next().unwrap_or(part);
        INTERNAL_TYPES.contains(&part) || (part.starts_with("Ffi") && part != PUBLIC_FFI_TYPE)
    })
}

fn entry(owner: &Item) -> Entry {
    let group = owner.namespace.as_deref().unwrap_or("global");
    // A backtick would end the link in `SUMMARY.md`, and the arity keeps
    // `Foo` and `Foo<T>` apart.
    let page = format!(
        "api/{}/{group}/{}.md",
        Language::CSharp.folder(),
        metadata_name(owner).replace('`', "-")
    );
    Entry {
        language: Language::CSharp,
        group: group.to_string(),
        name: without_namespace(&owner.full_name, owner).to_string(),
        kind: format!("{:?}", owner.kind).to_lowercase(),
        path: owner.full_name.clone(),
        page,
        content: Content::default(),
    }
}

fn written_page(page: TypePage, links: &Links) -> Entry {
    let TypePage {
        owner,
        mut entry,
        members,
    } = page;
    let mut sections = SECTIONS.map(|(heading, _)| Section {
        heading: heading.to_string(),
        members: Vec::new(),
    });
    for member in members {
        sections[member.section].members.push(Member {
            label: member.item.name.clone(),
            signature: signature(&member.item),
            docs: doc_text(&member.item, links),
            anchor: member.anchor,
        });
    }
    entry.content = Content {
        signature: signature(&owner),
        docs: doc_text(&owner, links),
        sections: sections.into(),
        lists: vec![
            name_list("Inherits", &owner.inheritance, links),
            name_list("Implements", &owner.implements, links),
            name_list("Derived classes", &owner.derived_classes, links),
        ],
    };
    entry
}

fn signature(item: &Item) -> String {
    let content = item.syntax.as_ref().map_or("", |syntax| &syntax.content);
    let lines: Vec<&str> = content
        .lines()
        .filter(|line| !line.starts_with(WEAVER_ATTRIBUTE))
        .collect();
    lines.join("\n")
}

fn name_list(heading: &str, uids: &[String], links: &Links) -> NameList {
    NameList {
        heading: heading.to_string(),
        names: uids.iter().map(|uid| links.name(uid).to_string()).collect(),
    }
}

/// Doc text is HTML by the time DocFX gives it to us, so it goes on the page as
/// HTML, out of reach of anything Markdown would make of its `*` and `_`.
fn doc_text(item: &Item, links: &Links) -> String {
    let mut parts: Vec<String> = [&item.summary, &item.remarks]
        .into_iter()
        .flatten()
        .map(|text| links.with_links(text))
        .collect();
    if let Some(syntax) = &item.syntax {
        parts.extend(parameter_list(
            "Type parameters",
            &syntax.type_parameters,
            links,
        ));
        parts.extend(parameter_list("Parameters", &syntax.parameters, links));
        let returns = syntax.returns.as_ref();
        if let Some(text) = returns.and_then(|returns| returns.description.as_ref()) {
            parts.push(format!("{}\n{}", label("Returns"), links.with_links(text)));
        }
    }
    let exceptions: Vec<(String, &String)> = item
        .exceptions
        .iter()
        .filter_map(|exception| Some((links.code(&exception.uid), exception.description.as_ref()?)))
        .collect();
    parts.extend(described_list("Exceptions", &exceptions, links));
    for example in &item.example {
        parts.push(format!(
            "{}\n{}",
            label("Example"),
            links.with_links(example)
        ));
    }
    parts
        .iter()
        .map(|part| html_block(part))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// A signature already gives every parameter's name and type, so only one with
/// something to add is listed.
fn parameter_list(heading: &str, parameters: &[Parameter], links: &Links) -> Option<String> {
    let described: Vec<(String, &String)> = parameters
        .iter()
        .filter_map(|parameter| {
            let text = parameter.description.as_ref()?;
            Some((format!("<code>{}</code>", parameter.id), text))
        })
        .collect();
    described_list(heading, &described, links)
}

fn described_list(heading: &str, rows: &[(String, &String)], links: &Links) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    let rows: Vec<String> = rows
        .iter()
        .map(|(name, text)| format!("<li>{name}: {}</li>", links.with_links(text)))
        .collect();
    Some(format!(
        "{}\n<ul>\n{}\n</ul>",
        label(heading),
        rows.join("\n")
    ))
}

fn label(text: &str) -> String {
    format!("<p><strong>{text}</strong></p>")
}

/// Markdown ends an HTML block at a blank line, which a code example may hold.
fn html_block(html: &str) -> String {
    let lines: Vec<&str> = html.trim().lines().map(str::trim_end).collect();
    let html = lines.join("\n").replace("\n\n", "\n&#10;");
    format!("<div class=\"doc-text\">\n{html}\n</div>")
}

#[derive(Default)]
struct Links {
    /// Every page's type and members, by id.
    urls: HashMap<String, String>,
    names: HashMap<String, String>,
}

impl Links {
    fn add_page(&mut self, page: &TypePage) {
        let url = site_link(&page.entry.page, None);
        self.urls.insert(page.owner.uid.clone(), url);
        for member in &page.members {
            let url = site_link(&page.entry.page, Some(&member.anchor));
            self.urls.insert(member.item.uid.clone(), url);
        }
    }

    fn name<'a>(&'a self, uid: &'a str) -> &'a str {
        self.names.get(uid).map_or_else(
            || {
                let path = uid.split('(').next().unwrap_or(uid);
                path.rsplit('.').next().unwrap_or(path)
            },
            String::as_str,
        )
    }

    /// A framework type or an internal one has no page, so it shows as code and
    /// never as a dead link.
    fn code(&self, uid: &str) -> String {
        let name = self
            .name(uid)
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        match self.urls.get(uid) {
            Some(url) => format!("<a href=\"{url}\"><code>{name}</code></a>"),
            None => format!("<code>{name}</code>"),
        }
    }

    /// Replaces DocFX's `<xref href="UID" ...></xref>`, which is empty because a
    /// DocFX site fills it in.
    fn with_links(&self, text: &str) -> String {
        const OPEN: &str = "<xref href=\"";
        const CLOSE: &str = "</xref>";
        let mut written = String::with_capacity(text.len());
        let mut rest = text;
        while let Some((before, after)) = rest.split_once(OPEN) {
            let Some((href, after)) = after.split_once('"') else {
                break;
            };
            let Some((_, after)) = after.split_once(CLOSE) else {
                break;
            };
            written.push_str(before);
            written.push_str(&self.code(&percent_decoded(href)));
            rest = after;
        }
        written.push_str(rest);
        written
    }
}

/// An href's backticks, commas and braces arrive escaped, and an id has only
/// ASCII in it.
fn percent_decoded(href: &str) -> String {
    let mut decoded = String::with_capacity(href.len());
    let mut rest = href;
    while let Some((before, after)) = rest.split_once('%') {
        decoded.push_str(before);
        let byte = after
            .get(..2)
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match byte {
            Some(byte) => {
                decoded.push(char::from(byte));
                rest = &after[2..];
            }
            None => {
                decoded.push('%');
                rest = after;
            }
        }
    }
    decoded.push_str(rest);
    decoded
}

#[cfg(test)]
#[path = "../../tests/docs/csharp/members/mod.rs"]
mod tests;

//! What an item's page lists beneath it. A page's members are planned before any
//! text is written, because doc text links to members of other pages and needs
//! their anchors to exist first.

use std::collections::{BTreeSet, HashMap};

use super::model::{Crate, Impl, Inner, Item, ItemSummary, StructKind, VariantKind};
use super::signature::{impl_header, item_signature, path_text, type_text};
use crate::docs::markdown::{LinkTarget, normalize_rust_fences, rewrite_links};
use crate::docs::{Anchors, Content, Member, NameList, Section};

/// A member on a page, before its text is written.
pub(super) struct PlannedMember {
    pub(super) id: u32,
    pub(super) anchor: String,
    /// The impl it comes from, when the signature needs that to make sense.
    header: Option<String>,
}

pub(super) struct PlannedSection {
    heading: &'static str,
    pub(super) members: Vec<PlannedMember>,
}

fn planned_member(
    anchors: &mut Anchors,
    krate: &Crate,
    id: u32,
    kind: &str,
    header: Option<&String>,
) -> Option<PlannedMember> {
    let name = krate.index.get(&id)?.name.as_deref()?;
    Some(PlannedMember {
        id,
        anchor: anchors.next(kind, name),
        header: header.cloned(),
    })
}

fn planned_section(
    anchors: &mut Anchors,
    krate: &Crate,
    heading: &'static str,
    kind: &str,
    ids: &[u32],
) -> PlannedSection {
    let members = ids
        .iter()
        .filter_map(|id| planned_member(anchors, krate, *id, kind, None))
        .collect();
    PlannedSection { heading, members }
}

pub(super) fn plan_sections(krate: &Crate, item: &Item) -> Vec<PlannedSection> {
    let mut anchors = Anchors::default();
    let (first, impls) = match &item.inner {
        Inner::Struct(body) => {
            let fields = match &body.kind {
                StructKind::Unit => Vec::new(),
                StructKind::Tuple(fields) => fields.iter().copied().flatten().collect(),
                StructKind::Plain { fields } => fields.clone(),
            };
            let section = planned_section(&mut anchors, krate, "Fields", "field", &fields);
            (section, &body.impls)
        }
        Inner::Union(body) => {
            let section = planned_section(&mut anchors, krate, "Fields", "field", &body.fields);
            (section, &body.impls)
        }
        Inner::Enum(body) => {
            let section =
                planned_section(&mut anchors, krate, "Variants", "variant", &body.variants);
            (section, &body.impls)
        }
        Inner::Trait(body) => return trait_sections(&mut anchors, krate, &body.items),
        _ => return Vec::new(),
    };
    let mut sections = vec![first];
    sections.extend(inherent_sections(&mut anchors, krate, impls));
    sections
}

/// Impls in the order the source has them, so a type's methods read in the order
/// its author grouped them. rustdoc's own order is not stable across builds.
fn inherent_impls<'a>(krate: &'a Crate, impls: &[u32]) -> Vec<&'a Impl> {
    let mut found: Vec<(&Item, &Impl)> = impls
        .iter()
        .filter_map(|id| krate.index.get(id))
        .filter_map(|item| match &item.inner {
            Inner::Impl(body) if body.r#trait.is_none() => Some((item, body.as_ref())),
            _ => None,
        })
        .collect();
    found.sort_by(|(a, _), (b, _)| a.span.cmp(&b.span));
    found.into_iter().map(|(_, body)| body).collect()
}

fn inherent_sections(anchors: &mut Anchors, krate: &Crate, impls: &[u32]) -> [PlannedSection; 3] {
    let mut constants = Vec::new();
    let mut types = Vec::new();
    let mut methods = Vec::new();
    for body in inherent_impls(krate, impls) {
        let header = impl_header(body);
        for &id in &body.items {
            let (kind, bucket) = match krate.index.get(&id).map(|item| &item.inner) {
                Some(Inner::Function(_)) => ("method", &mut methods),
                Some(Inner::AssocConst { .. }) => ("assoc_const", &mut constants),
                Some(Inner::AssocType { .. }) => ("assoc_type", &mut types),
                _ => continue,
            };
            bucket.extend(planned_member(anchors, krate, id, kind, header.as_ref()));
        }
    }
    [
        ("Associated constants", constants),
        ("Associated types", types),
        ("Methods", methods),
    ]
    .map(|(heading, members)| PlannedSection { heading, members })
}

fn trait_sections(anchors: &mut Anchors, krate: &Crate, items: &[u32]) -> Vec<PlannedSection> {
    let of_kind = |matches_kind: &dyn Fn(&Inner) -> bool| -> Vec<u32> {
        items
            .iter()
            .copied()
            .filter(|id| {
                krate
                    .index
                    .get(id)
                    .is_some_and(|item| matches_kind(&item.inner))
            })
            .collect()
    };
    let types = of_kind(&|inner| matches!(inner, Inner::AssocType { .. }));
    let constants = of_kind(&|inner| matches!(inner, Inner::AssocConst { .. }));
    let required = of_kind(&|inner| matches!(inner, Inner::Function(body) if !body.has_body));
    let provided = of_kind(&|inner| matches!(inner, Inner::Function(body) if body.has_body));
    vec![
        planned_section(anchors, krate, "Associated types", "assoc_type", &types),
        planned_section(
            anchors,
            krate,
            "Associated constants",
            "assoc_const",
            &constants,
        ),
        planned_section(anchors, krate, "Required methods", "method", &required),
        planned_section(anchors, krate, "Provided methods", "method", &provided),
    ]
}

/// Where a crate's doc links can go, once every page has been planned.
pub(super) struct Links<'a> {
    /// The crate's own items and members, by id.
    pub(super) local: &'a HashMap<u32, String>,
    /// Every crate's items, by the path they are defined at. Another crate's id
    /// means nothing here, but `paths` names what it points at.
    pub(super) by_path: &'a HashMap<String, String>,
    pub(super) paths: &'a HashMap<u32, ItemSummary>,
}

impl Links<'_> {
    /// A private item, a module or a foreign crate's item has no page, so its
    /// link shows as plain text and never as a dead link.
    fn target(&self, id: u32) -> LinkTarget {
        self.local
            .get(&id)
            .or_else(|| {
                let summary = self.paths.get(&id)?;
                self.by_path.get(&summary.path.join("::"))
            })
            .map_or(LinkTarget::Plain, |url| LinkTarget::Url(url.clone()))
    }
}

fn doc_text(item: &Item, links: &Links) -> String {
    let docs = normalize_rust_fences(item.docs.as_deref().unwrap_or_default());
    rewrite_links(&docs, &|key| match item.links.get(key) {
        Some(id) => Some(links.target(*id)),
        None if rustdoc_gave_up_on(key) && !docs.contains(&format!("[{key}]:")) => {
            Some(LinkTarget::Plain)
        }
        None => None,
    })
}

/// A link rustdoc could not resolve keeps its brackets or points nowhere, and a
/// link into the folders of rustdoc's own site has nothing here to land on. Text
/// such as `[N]` is not a link, and a web page is left as it is.
fn rustdoc_gave_up_on(key: &str) -> bool {
    !key.contains("://") && (key.starts_with('`') || key.contains("::") || key.contains(".html"))
}

pub(super) fn content(
    krate: &Crate,
    item: &Item,
    sections: &[PlannedSection],
    links: &Links,
) -> Content {
    Content {
        signature: item_signature(krate, item),
        docs: doc_text(item, links),
        sections: sections
            .iter()
            .map(|section| Section {
                heading: section.heading.to_string(),
                members: section
                    .members
                    .iter()
                    .filter_map(|member| written_member(krate, member, links))
                    .collect(),
            })
            .collect(),
        lists: name_lists(krate, item),
    }
}

fn written_member(krate: &Crate, member: &PlannedMember, links: &Links) -> Option<Member> {
    let item = krate.index.get(&member.id)?;
    let signature = item_signature(krate, item);
    Some(Member {
        label: item.name.clone()?,
        anchor: member.anchor.clone(),
        signature: match &member.header {
            Some(header) => format!("{header}\n{signature}"),
            None => signature,
        },
        docs: member_docs(krate, item, links),
    })
}

/// A struct variant's fields have no heading of their own, so their docs follow
/// the variant's.
fn member_docs(krate: &Crate, item: &Item, links: &Links) -> String {
    let mut docs = doc_text(item, links);
    let Inner::Variant(variant) = &item.inner else {
        return docs;
    };
    let VariantKind::Struct { fields } = &variant.kind else {
        return docs;
    };
    let lines: Vec<String> = fields
        .iter()
        .filter_map(|id| krate.index.get(id))
        .filter(|field| field.docs.is_some())
        .map(|field| {
            let name = field.name.as_deref().unwrap_or_default();
            let text = doc_text(field, links).replace('\n', "\n  ");
            format!("- `{name}`: {text}")
        })
        .collect();
    if !lines.is_empty() {
        if !docs.is_empty() {
            docs.push_str("\n\n");
        }
        docs.push_str(&lines.join("\n"));
    }
    docs
}

fn name_lists(krate: &Crate, item: &Item) -> Vec<NameList> {
    match &item.inner {
        Inner::Struct(body) => trait_impl_list(krate, &body.impls),
        Inner::Union(body) => trait_impl_list(krate, &body.impls),
        Inner::Enum(body) => trait_impl_list(krate, &body.impls),
        Inner::Trait(body) => vec![name_list(
            "Implementors",
            written_impls(krate, &body.implementations)
                .map(|body| type_text(&body.r#for))
                .collect(),
        )],
        _ => Vec::new(),
    }
}

fn trait_impl_list(krate: &Crate, impls: &[u32]) -> Vec<NameList> {
    vec![name_list(
        "Trait implementations",
        written_impls(krate, impls)
            .filter_map(|body| body.r#trait.as_ref())
            .map(path_text)
            .collect(),
    )]
}

fn name_list(heading: &str, names: BTreeSet<String>) -> NameList {
    NameList {
        heading: heading.to_string(),
        names: names.into_iter().collect(),
    }
}

/// The impls someone wrote. rustdoc also lists `Send`, `Sync` and every blanket
/// impl for each type, which outnumber them six to one and say nothing.
fn written_impls<'a>(krate: &'a Crate, impls: &'a [u32]) -> impl Iterator<Item = &'a Impl> {
    impls
        .iter()
        .filter_map(|id| match &krate.index.get(id)?.inner {
            Inner::Impl(body) => Some(body.as_ref()),
            _ => None,
        })
        .filter(|body| !body.is_synthetic && !body.is_negative && body.blanket_impl.is_none())
}

#[cfg(test)]
#[path = "../../tests/docs/rust/members/mod.rs"]
mod tests;

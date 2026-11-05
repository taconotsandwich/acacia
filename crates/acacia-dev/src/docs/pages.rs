//! Turns the entries into `docs/src`: one page per entry, one per namespace,
//! crate or surface, one per language, and the sidebar. Generated files are all this
//! writes, and `api/` is the only folder it replaces.

use std::{collections::BTreeMap, fmt::Write as _, fs, path::Path};

use super::{markdown::shift_headings, rust::SCRIPT_LIB, Entry, Language, SITE_ROOT};

const API_FOLDER: &str = "api";

const ROOT_NAMESPACE: &str = "Acacia.Engine";

/// A group with more entries than this splits its sidebar list by kind.
const KIND_FOLDER_MIN: usize = 40;

/// The order a group lists its kinds in, and the heading for each.
const KINDS: [(&str, &str); 19] = [
    ("class", "Classes"),
    ("struct", "Structs"),
    ("union", "Unions"),
    ("interface", "Interfaces"),
    ("trait", "Traits"),
    ("enum", "Enums"),
    ("delegate", "Delegates"),
    ("type_alias", "Type aliases"),
    ("function", "Functions"),
    ("macro", "Macros"),
    ("constant", "Constants"),
    ("static", "Statics"),
    ("element", "Elements"),
    ("attribute", "Attributes"),
    ("property", "Properties"),
    ("shorthand", "Shorthands"),
    ("selector", "Selectors"),
    ("pseudo-class", "Pseudo-classes"),
    ("pseudo-element", "Pseudo-elements"),
];

pub(super) fn write_site(source: &Path, mut entries: Vec<Entry>) -> Result<(), String> {
    entries.sort_by(|a, b| sort_key(a).cmp(&sort_key(b)));
    check_pages(&entries)?;
    let api = source.join(API_FOLDER);
    if api.exists() {
        fs::remove_dir_all(&api).map_err(|error| format!("clear {}: {error}", api.display()))?;
    }
    for language in entries.chunk_by(|a, b| a.language == b.language) {
        let page = language_page(language[0].language);
        write_file(&source.join(page), &render_language(language))?;
    }
    for group in entries.chunk_by(same_group) {
        write_file(&source.join(group_page(&group[0])), &render_group(group))?;
    }
    for entry in &entries {
        write_file(&source.join(&entry.page), &render_page(entry))?;
    }
    write_file(&source.join("SUMMARY.md"), &render_summary(&entries))?;
    println!("docs: wrote {} API pages", entries.len());
    Ok(())
}

/// Scripts use the script crate, so it comes ahead of the engine's own crates.
fn sort_key(entry: &Entry) -> (Language, bool, &str, &str, &str) {
    (
        entry.language,
        entry.group != SCRIPT_LIB,
        &entry.group,
        &entry.path,
        &entry.page,
    )
}

fn same_group(a: &Entry, b: &Entry) -> bool {
    a.language == b.language && a.group == b.group
}

/// Two paths that fold to one page would overwrite each other on a
/// case-insensitive disk and appear to work on a case-sensitive one, so the
/// build fails on every host.
fn check_pages(entries: &[Entry]) -> Result<(), String> {
    let mut owners = BTreeMap::new();
    for entry in entries {
        for (page, owner) in [
            (group_page(entry), entry.group.as_str()),
            (entry.page.clone(), entry.path.as_str()),
        ] {
            if let Some(other) = owners.insert(page.to_lowercase(), owner) {
                if other != owner {
                    return Err(format!("`{other}` and `{owner}` both need the page {page}"));
                }
            }
        }
    }
    Ok(())
}

/// A group's page sits beside its folder, not in it, so no group's page can
/// clash with a page for one of its entries.
fn group_page(entry: &Entry) -> String {
    format!(
        "{API_FOLDER}/{}/{}.md",
        entry.language.folder(),
        entry.group
    )
}

fn language_page(language: Language) -> String {
    format!("{API_FOLDER}/{}.md", language.folder())
}

/// The sidebar heading its group sits under. The sidebar writes a heading when
/// this changes, so two languages never share one.
fn part(entry: &Entry) -> &'static str {
    match entry.language {
        Language::CSharp => "Namespaces",
        Language::Rust if entry.group == SCRIPT_LIB => "Script API",
        Language::Rust => "Engine crates",
        Language::Html => "Elements and attributes",
        Language::Css => "Properties and selectors",
    }
}

/// Every namespace shares one root, which the sidebar has no need to repeat.
fn group_label(group: &str) -> &str {
    if group == ROOT_NAMESPACE {
        return "Engine";
    }
    group
        .strip_prefix(ROOT_NAMESPACE)
        .and_then(|rest| rest.strip_prefix('.'))
        .unwrap_or(group)
}

/// A group's entries under their kind headings, in `KINDS` order. A kind with
/// no heading yet still lists its entries, last and under its own name.
fn by_kind(group: &[Entry]) -> Vec<(&str, Vec<&Entry>)> {
    let mut sections = BTreeMap::<(usize, &str), Vec<&Entry>>::new();
    for entry in group {
        let known = KINDS.iter().position(|(kind, _)| *kind == entry.kind);
        let key = known.map_or((KINDS.len(), entry.kind.as_str()), |rank| {
            (rank, KINDS[rank].1)
        });
        sections.entry(key).or_default().push(entry);
    }
    sections
        .into_iter()
        .map(|((_, heading), entries)| (heading, entries))
        .collect()
}

/// What a page says, and the one place to change it. Members stay on their
/// owner's page: its headings are what the search links to.
fn render_page(entry: &Entry) -> String {
    let root = "../".repeat(entry.page.matches('/').count());
    let mut page = format!(
        "<span class=\"api-crumbs\">[{language}]({root}{language_page}) / \
         [{group}]({root}{group_page})</span>\n\n\
         # `{name}`\n\n\
         <span class=\"api-kind\">{kind}</span> `{path}`\n",
        language = entry.language.title(),
        language_page = language_page(entry.language),
        group = group_label(&entry.group),
        group_page = group_page(entry),
        name = entry.name,
        kind = entry.kind.replace('_', " "),
        path = entry.path,
    );
    let code = entry.language.code_label();
    let content = &entry.content;
    write_declaration(&mut page, code, &content.signature, &content.docs, 1);
    for section in content.sections.iter().filter(|s| !s.members.is_empty()) {
        let _ = write!(page, "\n## {}\n", section.heading);
        for member in &section.members {
            let _ = write!(page, "\n### `{}` {{#{}}}\n", member.label, member.anchor);
            write_declaration(&mut page, code, &member.signature, &member.docs, 3);
        }
    }
    for list in content.lists.iter().filter(|l| !l.names.is_empty()) {
        let names = list.names.iter().map(|name| format!("`{name}`"));
        let _ = write!(
            page,
            "\n## {}\n\n{}\n",
            list.heading,
            names.collect::<Vec<_>>().join(", ")
        );
    }
    page.replace(SITE_ROOT, &root)
}

/// `level` is the heading level of what is being declared, so doc headings
/// nest under it.
fn write_declaration(page: &mut String, code: &str, signature: &str, docs: &str, level: usize) {
    if !signature.is_empty() {
        let _ = write!(page, "\n```{code}\n{signature}\n```\n");
    }
    if !docs.is_empty() {
        let _ = write!(page, "\n{}\n", shift_headings(docs, level));
    }
}

/// `group` must be sorted. Its links are relative to the group's own page,
/// which sits beside the group's folder.
fn render_group(group: &[Entry]) -> String {
    let first = &group[0];
    let folder = format!("{API_FOLDER}/{}/", first.language.folder());
    let mut page = format!(
        "# `{name}`\n\n{language} {group_kind}, {count} APIs.\n",
        name = first.group,
        language = first.language.title(),
        group_kind = first.language.group_kind(),
        count = group.len(),
    );
    for (heading, section) in by_kind(group) {
        let _ = write!(page, "\n## {heading}\n\n");
        for entry in section {
            let link = entry.page.strip_prefix(&folder).unwrap_or(&entry.page);
            let _ = writeln!(page, "- [`{}`]({link})", label(entry));
        }
    }
    page
}

/// `entries` must be sorted and of one language. Its links are relative to the
/// language's page, which sits beside the language's folder.
fn render_language(entries: &[Entry]) -> String {
    let language = entries[0].language;
    let mut page = format!("# {}\n\n{} APIs.\n", language.title(), entries.len());
    let mut heading = None;
    for group in entries.chunk_by(same_group) {
        let first = &group[0];
        if heading != Some(part(first)) {
            heading = Some(part(first));
            let _ = write!(page, "\n## {}\n\n", part(first));
        }
        let page_path = group_page(first);
        let link = page_path
            .strip_prefix(&format!("{API_FOLDER}/"))
            .unwrap_or(&page_path);
        let _ = writeln!(page, "- [`{}`]({link}): {}", first.group, group.len());
    }
    page
}

/// `entries` must be sorted. Names go in code spans so `<T>` is not read as HTML.
fn render_summary(entries: &[Entry]) -> String {
    let mut summary = String::from("# Summary\n\n[Engine API](index.md)\n");
    for language in entries.chunk_by(|a, b| a.language == b.language) {
        let language = language[0].language;
        let _ = write!(
            summary,
            "\n[{}]({})\n",
            language.title(),
            language_page(language)
        );
    }
    let mut heading = None;
    for group in entries.chunk_by(same_group) {
        let first = &group[0];
        if heading != Some(part(first)) {
            heading = Some(part(first));
            let _ = write!(summary, "\n# {}\n\n", part(first));
        }
        let _ = writeln!(
            summary,
            "- [`{}`]({})",
            group_label(&first.group),
            group_page(first)
        );
        if group.len() > KIND_FOLDER_MIN {
            for (kind, section) in by_kind(group) {
                let _ = writeln!(summary, "  - [{kind}]()");
                for entry in section {
                    let _ = writeln!(summary, "    - [`{}`]({})", label(entry), entry.page);
                }
            }
        } else {
            for entry in group {
                let _ = writeln!(summary, "  - [`{}`]({})", label(entry), entry.page);
            }
        }
    }
    summary
}

/// Its path without the group the sidebar already shows it under.
fn label(entry: &Entry) -> &str {
    entry
        .path
        .strip_prefix(&entry.group)
        .and_then(|rest| rest.strip_prefix(entry.language.separator()))
        .unwrap_or(&entry.path)
}

fn write_file(path: &Path, contents: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    fs::write(path, contents).map_err(|error| format!("write {}: {error}", path.display()))
}

#[cfg(test)]
#[path = "../tests/docs/pages/mod.rs"]
mod tests;

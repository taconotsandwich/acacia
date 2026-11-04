//! Turns the entries into `docs/src`: one page per entry, one per namespace or
//! crate, and the sidebar. Generated files are all this writes, and `api/` is
//! the only folder it replaces.

use std::{collections::BTreeMap, fmt::Write as _, fs, path::Path};

use super::Entry;

const API_FOLDER: &str = "api";

pub(super) fn write_site(source: &Path, mut entries: Vec<Entry>) -> Result<(), String> {
    entries.sort_by(|a, b| {
        (a.language, &a.group, &a.path, &a.page).cmp(&(b.language, &b.group, &b.path, &b.page))
    });
    check_pages(&entries)?;
    let api = source.join(API_FOLDER);
    if api.exists() {
        fs::remove_dir_all(&api).map_err(|error| format!("clear {}: {error}", api.display()))?;
    }
    for entry in &entries {
        write_file(&source.join(&entry.page), &render_page(entry))?;
        write_file(&source.join(group_page(entry)), &render_group(entry))?;
    }
    write_file(&source.join("SUMMARY.md"), &render_summary(&entries))?;
    println!("docs: wrote {} API pages", entries.len());
    Ok(())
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

/// What a page says, and the one place to change when pages get real content.
fn render_page(entry: &Entry) -> String {
    format!(
        "# `{name}`\n\n\
         - Kind: {kind}\n\
         - Language: {language}\n\
         - {group_kind}: `{group}`\n\
         - Path: `{path}`\n\n\
         Content to be determined.\n",
        name = entry.name,
        kind = entry.kind.replace('_', " "),
        language = entry.language.title(),
        group_kind = capitalized(entry.language.group_kind()),
        group = entry.group,
        path = entry.path,
    )
}

fn render_group(entry: &Entry) -> String {
    format!(
        "# `{group}`\n\n{language} {group_kind}.\n",
        group = entry.group,
        language = entry.language.title(),
        group_kind = entry.language.group_kind(),
    )
}

fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// `entries` must be sorted. Names go in code spans so `<T>` is not read as HTML.
fn render_summary(entries: &[Entry]) -> String {
    let mut summary = String::from("# Summary\n\n[Engine API](index.md)\n");
    let mut language = None;
    let mut group = None;
    for entry in entries {
        if language != Some(entry.language) {
            language = Some(entry.language);
            group = None;
            let _ = write!(summary, "\n# {}\n\n", entry.language.title());
        }
        if group != Some(entry.group.as_str()) {
            group = Some(entry.group.as_str());
            let _ = writeln!(summary, "- [`{}`]({})", entry.group, group_page(entry));
        }
        let _ = writeln!(summary, "  - [`{}`]({})", label(entry), entry.page);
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

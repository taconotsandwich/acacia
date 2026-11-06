//! `just docs`: builds the engine API site in `docs/_site`, one page per public
//! C# type and Rust item, and per HTML and CSS name the UI system accepts. The
//! contents come from the code rather than a list: the `Acacia.Engine` assembly
//! names the C# types, rustdoc's JSON the Rust items and the UI authoring manifest
//! the rest, so a new one has a page on the next build and a removed one has none.
//! What a page says is decided in one place, `pages::render_page`.

mod csharp;
mod markdown;
mod pages;
mod rust;
mod ui;

use std::{collections::HashMap, path::Path, process::Command};

use acacia_dev_support::cargo_target::cargo_target_dir;
use acacia_dev_support::dev_tools::PINS;
use acacia_dev_support::process_helpers::exit_status_label;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Language {
    CSharp,
    Rust,
    Html,
    Css,
}

impl Language {
    const fn title(self) -> &'static str {
        match self {
            Self::CSharp => "C#",
            Self::Rust => "Rust",
            Self::Html => "HTML",
            Self::Css => "CSS",
        }
    }

    /// The folder under `api/` holding this language's pages.
    const fn folder(self) -> &'static str {
        match self {
            Self::CSharp => "csharp",
            Self::Rust => "rust",
            Self::Html => "html",
            Self::Css => "css",
        }
    }

    const fn group_kind(self) -> &'static str {
        match self {
            Self::CSharp => "namespace",
            Self::Rust => "crate",
            Self::Html | Self::Css => "surface",
        }
    }

    const fn separator(self) -> &'static str {
        match self {
            Self::CSharp | Self::Html | Self::Css => ".",
            Self::Rust => "::",
        }
    }

    /// The label on a code block of this language.
    const fn code_label(self) -> &'static str {
        match self {
            Self::CSharp => "csharp",
            Self::Rust => "rust",
            Self::Html => "html",
            Self::Css => "css",
        }
    }
}

/// One public API, and so one page of the site.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Entry {
    language: Language,
    /// The namespace, crate or UI surface it is listed under.
    group: String,
    name: String,
    kind: String,
    /// Its full path, spelled the way its language spells it.
    path: String,
    /// Its page, relative to `docs/src`.
    page: String,
    content: Content,
}

/// What an entry's page says about it. Anything empty is left off the page.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Content {
    /// Its declaration, as code.
    signature: String,
    /// Its doc text. Markdown, with links to the site starting at `SITE_ROOT`.
    docs: String,
    sections: Vec<Section>,
    lists: Vec<NameList>,
}

/// Members of one kind, such as a type's methods.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Section {
    heading: String,
    members: Vec<Member>,
}

/// A member lives on its owner's page, under a heading of its own.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Member {
    label: String,
    /// Unique on the page.
    anchor: String,
    signature: String,
    docs: String,
}

/// Names with no text of their own, such as a trait's implementors.
#[derive(Clone, Debug, Eq, PartialEq)]
struct NameList {
    heading: String,
    names: Vec<String>,
}

/// Starts a link to a page of the site, until `pages::render_page` knows how
/// deep the linking page sits.
const SITE_ROOT: &str = "site-root:/";

/// A link to a page of the site, or to a member on it. It names the built page,
/// because mdBook leaves links inside raw HTML as they are.
fn site_link(page: &str, anchor: Option<&str>) -> String {
    let built = page.strip_suffix(".md").unwrap_or(page);
    match anchor {
        Some(anchor) => format!("{SITE_ROOT}{built}.html#{anchor}"),
        None => format!("{SITE_ROOT}{built}.html"),
    }
}

/// Gives a page's members their anchors. Overloads share a name, so the later
/// ones take a counter.
#[derive(Default)]
struct Anchors(HashMap<String, usize>);

impl Anchors {
    fn next(&mut self, kind: &str, name: &str) -> String {
        let name: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let anchor = format!("{kind}.{name}");
        let count = self.0.entry(anchor.clone()).or_default();
        *count += 1;
        match *count {
            1 => anchor,
            later => format!("{anchor}-{}", later - 1),
        }
    }
}

pub(super) fn docs(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just docs".to_string());
    }
    // Checked first: the inventories below take minutes on a clean checkout.
    check_mdbook(&PINS.mdbook, &mdbook_version())?;
    let root = acacia_dev_support::workspace_root()?;
    let work = cargo_target_dir(&root).join("acacia-dev/docs");
    let mut entries = csharp::entries(&root, &work)?;
    entries.extend(rust::entries(&root, &work)?);
    entries.extend(ui::entries()?);
    let site = root.join("docs");
    pages::write_site(&site.join("src"), entries)?;
    run(
        Command::new("mdbook").arg("build").arg(&site),
        "mdbook build",
    )
}

/// What `mdbook --version` printed, or why it could not run.
fn mdbook_version() -> String {
    match Command::new("mdbook").arg("--version").output() {
        Ok(output) => String::from_utf8_lossy(&output.stdout).trim().to_string(),
        Err(error) => error.to_string(),
    }
}

fn check_mdbook(pin: &str, found: &str) -> Result<(), String> {
    if found == format!("mdbook v{pin}") {
        return Ok(());
    }
    Err(format!(
        "mdbook {pin} is required, found {found:?}; run: cargo install mdbook --version {pin} --locked"
    ))
}

fn run(command: &mut Command, what: &str) -> Result<(), String> {
    let status = command
        .status()
        .map_err(|error| format!("{what}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{what} failed with {}", exit_status_label(status)))
    }
}

fn read_text(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("read {}: {error}", path.display()))
}

#[cfg(test)]
#[path = "tests/docs/mod.rs"]
mod tests;

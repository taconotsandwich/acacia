//! `just docs`: builds the engine API site in `docs/_site`, one page per public
//! C# type and Rust item. The contents come from the code rather than a list:
//! the `Acacia.Engine` assembly names the C# types and rustdoc's JSON the Rust
//! items, so a new public type has a page on the next build and a removed one
//! has none. What a page says is decided in one place, `pages::render_page`.

mod csharp;
mod pages;
mod rust;

use std::{path::Path, process::Command};

use crate::cargo_target::cargo_target_dir;
use crate::dev_tools::PINS;
use crate::process_helpers::exit_status_label;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Language {
    CSharp,
    Rust,
}

impl Language {
    const fn title(self) -> &'static str {
        match self {
            Self::CSharp => "C#",
            Self::Rust => "Rust",
        }
    }

    /// The folder under `api/` holding this language's pages.
    const fn folder(self) -> &'static str {
        match self {
            Self::CSharp => "csharp",
            Self::Rust => "rust",
        }
    }

    const fn group_kind(self) -> &'static str {
        match self {
            Self::CSharp => "namespace",
            Self::Rust => "crate",
        }
    }

    const fn separator(self) -> &'static str {
        match self {
            Self::CSharp => ".",
            Self::Rust => "::",
        }
    }
}

/// One public API, and so one page of the site.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Entry {
    language: Language,
    /// The namespace or crate it is listed under.
    group: String,
    name: String,
    kind: String,
    /// Its full path, spelled the way its language spells it.
    path: String,
    /// Its page, relative to `docs/src`.
    page: String,
}

pub(super) fn docs(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just docs".to_string());
    }
    // Checked first: the inventories below take minutes on a clean checkout.
    check_mdbook(&PINS.mdbook, &mdbook_version())?;
    let root = super::workspace_root()?;
    let work = cargo_target_dir(&root).join("acacia-dev/docs");
    let mut entries = csharp::entries(&root, &work)?;
    entries.extend(rust::entries(&root, &work)?);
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

//! Acronyms in public PascalCase declarations. Snake case and constant names
//! follow Rust casing independently of the words they contain.

use std::fs;
use std::path::Path;

use acacia_dev_support::git_source_files;
use syn::{Item, Visibility};

use super::Violation;

pub(super) const RULE_ID: &str = "rust.acronym-spelling";

pub(super) fn check_workspace(root: &Path) -> Result<Vec<Violation>, String> {
    let files = git_source_files::enumerate(
        root,
        ["--", "crates/*/src/*.rs"],
        "list Rust source files",
        "git returned a non-UTF-8 Rust source path",
        |command| command.output(),
        Some,
    )
    .map_err(|error| error.to_string())?;
    let mut violations = Vec::new();
    for file in files {
        let source = fs::read_to_string(root.join(&file)).map_err(|e| format!("read {file}: {e}"))?;
        if !source.contains("pub ") {
            continue;
        }
        let parsed = syn::parse_file(&source).map_err(|e| format!("parse {file}: {e}"))?;
        check_items(&file, &parsed.items, &mut violations);
    }
    Ok(violations)
}

fn check_items(file: &str, items: &[Item], violations: &mut Vec<Violation>) {
    for item in items {
        let (vis, ident) = match item {
            Item::Mod(m) => {
                if let Some((_, contents)) = &m.content {
                    check_items(file, contents, violations);
                }
                continue;
            }
            Item::Struct(s) => (&s.vis, &s.ident),
            Item::Union(u) => (&u.vis, &u.ident),
            Item::Type(t) => (&t.vis, &t.ident),
            Item::Trait(t) => (&t.vis, &t.ident),
            Item::Enum(e) => (&e.vis, &e.ident),
            _ => continue,
        };
        if !matches!(vis, Visibility::Public(_)) {
            continue;
        }
        let mut check = |name: String, subject: String| {
            if let Some((word, replacement)) = correction(&name) {
                violations.push(Violation {
                    rule: RULE_ID,
                    location: file.to_owned(),
                    subject,
                    message: format!("spell {word} as {replacement}"),
                });
            }
        };
        check(ident.to_string(), ident.to_string());
        if let Item::Enum(e) = item {
            for variant in &e.variants {
                check(variant.ident.to_string(), format!("{ident}::{}", variant.ident));
            }
        }
    }
}

fn correction(name: &str) -> Option<(&str, String)> {
    let bytes = name.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_uppercase() || (i > 0 && bytes[i] == b'D' && matches!(bytes[i - 1], b'2' | b'3')) {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_uppercase() {
            i += 1;
        }
        let end = i;
        while i < bytes.len() && bytes[i].is_ascii_lowercase() {
            i += 1;
        }
        // In GPUReadback the R belongs to Readback. A plural s belongs to the acronym.
        let tail = &name[end..i];
        if !tail.is_empty() && tail != "s" {
            let word = &name[end - 1..i];
            if matches!(
                word,
                "Ui" | "Ik" | "Gc" | "Io" | "Ai" | "Ar" | "Vr" | "Xr" | "Uv" | "Ip" | "Os" | "Fk"
            ) {
                return Some((word, word.to_ascii_uppercase()));
            }
        }
        let word = &name[start..end - usize::from(!tail.is_empty() && tail != "s")];
        if word.len() >= 3 {
            return Some((word, format!("{}{}", &word[..1], word[1..].to_ascii_lowercase())));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_words_plurals_and_dimensions() {
        for good in [
            "Gpu", "Vca", "Http", "Url", "Hdr", "Rgba", "UIWidget", "IK", "GC", "IO", "View2DUI", "View3D", "Guid",
        ] {
            assert_eq!(correction(good), None, "{good}");
        }
        for (bad, expected) in [
            ("AsyncGPUReadback", "Gpu"),
            ("GetAllVCAs", "Vca"),
            ("HelpURLAttribute", "Url"),
            ("HTTP", "Http"),
            ("HDR", "Hdr"),
            ("RGBA8", "Rgba"),
            ("UiPanel", "UI"),
            ("Ik", "IK"),
            ("Gc", "GC"),
            ("Io", "IO"),
        ] {
            assert_eq!(correction(bad).unwrap().1, expected);
        }
    }

    #[test]
    fn checks_public_types_and_variants_only() {
        let file = syn::parse_file("mod m { pub enum GPU { Io, Hdr } struct URL; pub const RGBA: u8 = 0; }").unwrap();
        let mut violations = Vec::new();
        check_items("src/lib.rs", &file.items, &mut violations);
        assert_eq!(violations.len(), 2);
        assert_eq!(violations[0].subject, "GPU");
        assert_eq!(violations[1].subject, "GPU::Io");
    }
}

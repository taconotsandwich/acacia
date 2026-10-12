//! The files a workspace target compiles: the root file Cargo metadata names
//! for it, then every module it declares, by `#[path]` or by the 2018 layout,
//! and every item-level `include!` of a literal path, transitively.

use std::path::{Path, PathBuf};

use syn::{Expr, Item, Lit, Meta};

/// Every file of the module tree rooted at `root`, the root first.
pub(super) fn module_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    // A crate root declares its modules beside itself, as a `mod.rs` does.
    visit_file(root, &folder(root), &mut files)?;
    Ok(files)
}

fn folder(file: &Path) -> PathBuf {
    file.parent().unwrap_or(Path::new("")).to_path_buf()
}

fn parse(file: &Path) -> Result<syn::File, String> {
    let text = std::fs::read_to_string(file)
        .map_err(|error| format!("read {}: {error}", file.display()))?;
    syn::parse_file(&text).map_err(|error| format!("parse {}: {error}", file.display()))
}

/// Reads `file`, whose `mod x;` declarations find `x` in `children`.
fn visit_file(file: &Path, children: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let syntax = parse(file)?;
    files.push(file.to_path_buf());
    visit_items(&syntax.items, file, children, &folder(file), files)
}

/// `children` is where `mod x;` finds `x.rs` or `x/mod.rs`; `paths` is where
/// `#[path]` resolves, the file's folder or, inside an inline module, that
/// module's folder.
fn visit_items(
    items: &[Item],
    file: &Path,
    children: &Path,
    paths: &Path,
    files: &mut Vec<PathBuf>,
) -> Result<(), String> {
    for item in items {
        match item {
            Item::Mod(module) => {
                let name = module.ident.to_string();
                let inner = children.join(&name);
                if let Some((_, content)) = &module.content {
                    visit_items(content, file, &inner, &inner, files)?;
                } else if let Some(path) = path_attribute(&module.attrs) {
                    // Rust reads a `#[path]` file as a `mod.rs`: its modules
                    // sit beside it.
                    let target = paths.join(path);
                    visit_file(&target, &folder(&target), files)?;
                } else {
                    let flat = children.join(format!("{name}.rs"));
                    let nested = inner.join("mod.rs");
                    let target = if flat.is_file() { flat } else { nested };
                    visit_file(&target, &inner, files)?;
                }
            }
            Item::Macro(item) if item.mac.path.is_ident("include") => {
                // A path built by other macros, such as one under `OUT_DIR`,
                // names a generated file outside the tree.
                let Ok(path) = item.mac.parse_body::<syn::LitStr>() else {
                    continue;
                };
                let target = folder(file).join(path.value());
                let syntax = parse(&target)?;
                files.push(target.clone());
                // The included items join the including module.
                visit_items(&syntax.items, &target, children, paths, files)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn path_attribute(attributes: &[syn::Attribute]) -> Option<String> {
    attributes
        .iter()
        .find_map(|attribute| match &attribute.meta {
            Meta::NameValue(value) if value.path.is_ident("path") => match &value.value {
                Expr::Lit(literal) => match &literal.lit {
                    Lit::Str(path) => Some(path.value()),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        })
}

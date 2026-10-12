//! Where rustc finds module files: a `mod` item, its `#[path]` and an
//! `include!` resolve against the directory and ownership of the module that
//! holds them, which rustc's expander tracks as it descends.

use std::path::{Path, PathBuf};

use syn::{
    buffer::{Cursor, TokenBuffer},
    ext::IdentExt,
    punctuated::Punctuated,
    Attribute, Expr, ExprLit, ItemMod, Lit, Macro, Meta, MetaNameValue, Token,
};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Ownership {
    /// A module; `Some(name)` is a non-mod-rs file `name.rs`, whose
    /// submodules live in `<dir>/<name>/`.
    Owned(Option<String>),
    /// A block, where a `mod` item loads a file only through `#[path]`.
    Block,
}

/// The directory the items of a module, or of a block inside one, resolve
/// `mod` and `#[path]` against.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct ModuleContext {
    dir: PathBuf,
    ownership: Ownership,
}

pub(crate) enum DeclaredModule {
    /// An inline module, whose items resolve in this context.
    Inline(ModuleContext),
    /// An out-of-line module's file, whose items resolve in this context.
    File(PathBuf, ModuleContext),
}

/// A `mod` item resolved in its context, with its `#[path]` literal and
/// what that literal resolves to when it has one.
pub(crate) struct Declaration {
    pub(crate) path: Option<(String, PathBuf)>,
    pub(crate) module: DeclaredModule,
}

impl ModuleContext {
    /// The context of a mod-rs file: a crate root, a `mod.rs`, a file a
    /// `#[path]` loads, or a file an `include!` splices.
    pub(crate) fn mod_rs(file: &Path) -> Self {
        Self::file(file, Ownership::Owned(None))
    }

    fn file(file: &Path, ownership: Ownership) -> Self {
        Self {
            dir: file.parent().unwrap_or(Path::new("")).to_path_buf(),
            ownership,
        }
    }

    /// The context of a block inside this module.
    pub(crate) fn block(&self) -> Self {
        Self {
            dir: self.dir.clone(),
            ownership: Ownership::Block,
        }
    }

    /// Resolves the `mod` item `item` declared in this context; `exists`
    /// says whether a candidate file exists.
    pub(crate) fn declare(
        &self,
        item: &ItemMod,
        exists: impl Fn(&Path) -> bool,
    ) -> Result<Declaration, String> {
        let name = item.ident.unraw().to_string();
        if item.attrs.iter().any(sets_path_conditionally) {
            return Err(format!(
                "`mod {name}` takes its path from cfg_attr, which cannot be resolved"
            ));
        }
        let path = path_literal(&item.attrs)
            .map_err(|message| format!("`mod {name}`: {message}"))?
            .map(|literal| {
                let resolved = normalize(&self.dir.join(&literal));
                (literal, resolved)
            });
        let explicit = path.as_ref().map(|(_, resolved)| resolved.clone());
        let module = match (&item.content, explicit) {
            // An inline module's `#[path]` names its directory.
            (Some(_), Some(dir)) => DeclaredModule::Inline(Self {
                dir,
                ownership: Ownership::Owned(None),
            }),
            (Some(_), None) => {
                let mut dir = self.dir.clone();
                let ownership = match &self.ownership {
                    Ownership::Owned(relative) => {
                        dir.extend(relative);
                        Ownership::Owned(None)
                    }
                    Ownership::Block => Ownership::Block,
                };
                dir.push(&name);
                DeclaredModule::Inline(Self { dir, ownership })
            }
            (None, Some(file)) => {
                let context = Self::mod_rs(&file);
                DeclaredModule::File(file, context)
            }
            (None, None) => self.default_file(&name, exists)?,
        };
        Ok(Declaration { path, module })
    }

    /// The file rustc loads for `mod name;` without `#[path]`.
    fn default_file(
        &self,
        name: &str,
        exists: impl Fn(&Path) -> bool,
    ) -> Result<DeclaredModule, String> {
        let Ownership::Owned(relative) = &self.ownership else {
            return Err(format!(
                "`mod {name};` inside a block loads no file without #[path]"
            ));
        };
        let dir = relative
            .as_ref()
            .map_or(self.dir.clone(), |relative| self.dir.join(relative));
        let flat = dir.join(format!("{name}.rs"));
        let nested = dir.join(name).join("mod.rs");
        match (exists(&flat), exists(&nested)) {
            (true, false) => {
                let context = Self::file(&flat, Ownership::Owned(Some(name.to_owned())));
                Ok(DeclaredModule::File(flat, context))
            }
            (false, true) => {
                let context = Self::mod_rs(&nested);
                Ok(DeclaredModule::File(nested, context))
            }
            (found, _) => Err(format!(
                "`mod {name};` resolves to {} of {} and {}",
                if found { "both" } else { "neither" },
                flat.display(),
                nested.display()
            )),
        }
    }
}

/// The literal and the file of `include!("literal")` in `file`, which
/// resolves against `file`'s own directory. `None` for any other macro and
/// for an include! of a computed path, which splices build output.
pub(crate) fn included_file(file: &Path, mac: &Macro) -> Option<(String, PathBuf)> {
    let names = mac
        .path
        .segments
        .iter()
        .map(|segment| segment.ident.unraw().to_string())
        .collect::<Vec<_>>();
    if names != ["include"] && names != ["std", "include"] && names != ["core", "include"] {
        return None;
    }
    let literal = mac.parse_body::<syn::LitStr>().ok()?.value();
    let resolved = normalize(&file.parent().unwrap_or(Path::new("")).join(&literal));
    Some((literal, resolved))
}

/// Module wiring inside a macro's tokens, which only its expansion places:
/// an include!, a `#[path]` attribute, or an out-of-line `mod name;`.
pub(crate) fn hidden_wiring(mac: &Macro) -> Option<&'static str> {
    hidden_wiring_in(TokenBuffer::new2(mac.tokens.clone()).begin())
}

fn hidden_wiring_in(mut cursor: Cursor<'_>) -> Option<&'static str> {
    let is_punct = |cursor: Cursor<'_>, expected: char| {
        cursor
            .punct()
            .is_some_and(|(punct, _)| punct.as_char() == expected)
    };
    while let Some((_, next)) = cursor.token_tree() {
        if let Some((inside, ..)) = cursor.any_group() {
            if let Some(hidden) = hidden_wiring_in(inside) {
                return Some(hidden);
            }
        }
        if let Some((ident, after)) = cursor.ident() {
            if ident == "include" && is_punct(after, '!') {
                return Some("an include!");
            }
            // `mod name;`, or `mod $name;` in a macro_rules body.
            let name = after
                .punct()
                .filter(|(punct, _)| punct.as_char() == '$')
                .map_or(after, |(_, name)| name);
            if ident == "mod" && name.ident().is_some_and(|(_, end)| is_punct(end, ';')) {
                return Some("an out-of-line module");
            }
        }
        if is_punct(cursor, '#') {
            if let Some((inside, ..)) = cursor.punct().and_then(|(_, after)| after.any_group()) {
                if inside.ident().is_some_and(|(ident, _)| ident == "path") {
                    return Some("a #[path] attribute");
                }
            }
        }
        cursor = next;
    }
    None
}

/// The first `#[path = "..."]` value, which is the one rustc takes.
fn path_literal(attributes: &[Attribute]) -> Result<Option<String>, String> {
    let Some(attribute) = attributes
        .iter()
        .find(|attribute| attribute.path().is_ident("path"))
    else {
        return Ok(None);
    };
    match &attribute.meta {
        Meta::NameValue(MetaNameValue {
            value:
                Expr::Lit(ExprLit {
                    lit: Lit::Str(literal),
                    ..
                }),
            ..
        }) => Ok(Some(literal.value())),
        _ => Err("`path` must be a string literal".to_owned()),
    }
}

/// Whether a `cfg_attr` attribute sets `path`, at any nesting depth.
fn sets_path_conditionally(attribute: &Attribute) -> bool {
    attribute.path().is_ident("cfg_attr") && names_path(&attribute.meta)
}

fn names_path(meta: &Meta) -> bool {
    match meta {
        Meta::NameValue(value) => value.path.is_ident("path"),
        Meta::List(list) if list.path.is_ident("cfg_attr") => list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .is_ok_and(|nested| nested.iter().skip(1).any(names_path)),
        Meta::Path(_) | Meta::List(_) => false,
    }
}

fn normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

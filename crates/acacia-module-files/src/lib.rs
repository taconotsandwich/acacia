//! Where rustc finds module files: a `mod` item, its `#[path]` and an
//! `include!` resolve against the directory and ownership of the module that
//! holds them, which rustc's expander tracks as it descends.

#![forbid(unsafe_code)]

use std::fmt;
use std::path::{Path, PathBuf};

use syn::{
    Attribute, Expr, ExprLit, ItemMod, Lit, Macro, Meta, MetaNameValue, Token, UseTree,
    buffer::{Cursor, TokenBuffer},
    ext::IdentExt,
    punctuated::Punctuated,
};

/// The directory the items of a module, or of a block inside one, resolve
/// `mod` and `#[path]` against.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ModuleContext {
    dir: PathBuf,
    /// `Some(name)` in a non-mod-rs file `name.rs`, whose submodules live in
    /// `<dir>/<name>/`.
    relative: Option<String>,
    /// In a block, where a `mod` item loads a file only through `#[path]`.
    in_block: bool,
}

pub enum DeclaredModule {
    /// An inline module, whose items resolve in this context.
    Inline(ModuleContext),
    /// An out-of-line module's file, whose items resolve in this context.
    File(PathBuf, ModuleContext),
}

/// A `mod` item resolved in its context.
pub struct Declaration {
    /// Its `#[path]` literal and what that resolves to.
    pub path: Option<(String, PathBuf)>,
    pub module: DeclaredModule,
}

/// Why a `mod` item cannot be resolved to a module file or inline directory.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ModuleDeclareError {
    /// A `cfg_attr` sets `#[path]` conditionally.
    ConditionalPath { name: String },
    /// A `#[path]` attribute's value is not a string literal.
    NonLiteralPath { name: String },
    /// An out-of-line `mod name;` inside a block has no `#[path]` attribute.
    OutOfLineInBlock { name: String },
    /// Both `name.rs` and `name/mod.rs` exist for `mod name;`.
    AmbiguousFile {
        name: String,
        flat: PathBuf,
        nested: PathBuf,
    },
    /// Neither `name.rs` nor `name/mod.rs` exists for `mod name;`.
    MissingFile {
        name: String,
        flat: PathBuf,
        nested: PathBuf,
    },
}

impl fmt::Display for ModuleDeclareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConditionalPath { name } => {
                write!(f, "`mod {name}` takes its path from cfg_attr, which cannot be resolved")
            }
            Self::NonLiteralPath { name } => write!(f, "`mod {name}`: `path` must be a string literal"),
            Self::OutOfLineInBlock { name } => {
                write!(f, "`mod {name};` inside a block loads no file without #[path]")
            }
            Self::AmbiguousFile { name, flat, nested } => {
                write!(
                    f,
                    "`mod {name};` resolves to both of {} and {}",
                    flat.display(),
                    nested.display()
                )
            }
            Self::MissingFile { name, flat, nested } => {
                write!(
                    f,
                    "`mod {name};` resolves to neither of {} and {}",
                    flat.display(),
                    nested.display()
                )
            }
        }
    }
}

impl std::error::Error for ModuleDeclareError {}

impl ModuleContext {
    /// The context of a mod-rs file: a crate root, a `mod.rs`, a file a
    /// `#[path]` loads, or a file an `include!` splices.
    pub fn mod_rs(file: &Path) -> Self {
        Self::file(file, None)
    }

    fn file(file: &Path, relative: Option<String>) -> Self {
        Self {
            dir: file.parent().unwrap_or(Path::new("")).to_path_buf(),
            relative,
            in_block: false,
        }
    }

    /// The context of a block inside this module.
    pub fn block(&self) -> Self {
        Self {
            dir: self.dir.clone(),
            relative: None,
            in_block: true,
        }
    }

    /// Resolves the `mod` item `item` declared in this context; `exists`
    /// says whether a candidate file exists.
    pub fn declare(&self, item: &ItemMod, exists: impl Fn(&Path) -> bool) -> Result<Declaration, ModuleDeclareError> {
        let name = item.ident.unraw().to_string();
        if item.attrs.iter().any(sets_path_conditionally) {
            return Err(ModuleDeclareError::ConditionalPath { name });
        }
        let path = path_literal(&item.attrs, &name)?.map(|literal| {
            let resolved = normalize(&self.dir.join(&literal));
            (literal, resolved)
        });
        let explicit = path.as_ref().map(|(_, resolved)| resolved.clone());
        let module = match (&item.content, explicit) {
            // An inline module's `#[path]` names its directory.
            (Some(_), Some(dir)) => DeclaredModule::Inline(Self {
                dir,
                relative: None,
                in_block: false,
            }),
            (Some(_), None) => {
                let mut dir = self.dir.clone();
                dir.extend(&self.relative);
                dir.push(&name);
                DeclaredModule::Inline(Self {
                    dir,
                    relative: None,
                    in_block: self.in_block,
                })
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
    fn default_file(&self, name: &str, exists: impl Fn(&Path) -> bool) -> Result<DeclaredModule, ModuleDeclareError> {
        if self.in_block {
            return Err(ModuleDeclareError::OutOfLineInBlock { name: name.to_owned() });
        }
        let mut dir = self.dir.clone();
        dir.extend(&self.relative);
        let flat = dir.join(format!("{name}.rs"));
        let nested = dir.join(name).join("mod.rs");
        match (exists(&flat), exists(&nested)) {
            (true, false) => {
                let context = Self::file(&flat, Some(name.to_owned()));
                Ok(DeclaredModule::File(flat, context))
            }
            (false, true) => {
                let context = Self::mod_rs(&nested);
                Ok(DeclaredModule::File(nested, context))
            }
            (true, true) => Err(ModuleDeclareError::AmbiguousFile {
                name: name.to_owned(),
                flat,
                nested,
            }),
            (false, false) => Err(ModuleDeclareError::MissingFile {
                name: name.to_owned(),
                flat,
                nested,
            }),
        }
    }
}

/// The literal and the file of `include!("literal")` in `file`, which
/// resolves against `file`'s own directory. `None` for any other macro and
/// for an include! of a computed path, which splices build output.
pub fn included_file(file: &Path, mac: &Macro) -> Option<(String, PathBuf)> {
    if !is_include(mac) {
        return None;
    }
    let literal = mac.parse_body::<syn::LitStr>().ok()?.value();
    let resolved = normalize(&file.parent().unwrap_or(Path::new("")).join(&literal));
    Some((literal, resolved))
}

/// Whether `mac` is the built-in `include!`, by any path that names it.
pub fn is_include(mac: &Macro) -> bool {
    let names = mac
        .path
        .segments
        .iter()
        .map(|segment| segment.ident.unraw().to_string())
        .collect::<Vec<_>>();
    names == ["include"] || names == ["std", "include"] || names == ["core", "include"]
}

/// Whether a `use` tree renames `include`, whose uses then name no
/// `include!` a walk can see.
pub fn aliases_include(tree: &UseTree) -> bool {
    match tree {
        UseTree::Path(path) => aliases_include(&path.tree),
        UseTree::Rename(rename) => rename.ident.unraw() == "include",
        UseTree::Group(group) => group.items.iter().any(aliases_include),
        UseTree::Name(_) | UseTree::Glob(_) => false,
    }
}

/// Module wiring inside a macro's tokens, which only its expansion places:
/// an include!, a `#[path]` attribute, or an out-of-line `mod name;`.
pub fn hidden_wiring(mac: &Macro) -> Option<&'static str> {
    hidden_wiring_in(TokenBuffer::new2(mac.tokens.clone()).begin())
}

fn hidden_wiring_in(mut cursor: Cursor<'_>) -> Option<&'static str> {
    let is_punct =
        |cursor: Cursor<'_>, expected: char| cursor.punct().is_some_and(|(punct, _)| punct.as_char() == expected);
    while let Some((_, next)) = cursor.token_tree() {
        if let Some((inside, ..)) = cursor.any_group()
            && let Some(hidden) = hidden_wiring_in(inside)
        {
            return Some(hidden);
        }
        if let Some((ident, after)) = cursor.ident() {
            if ident.unraw() == "include" && is_punct(after, '!') {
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
        if is_punct(cursor, '#')
            && let Some((inside, ..)) = cursor.punct().and_then(|(_, after)| after.any_group())
            && inside.ident().is_some_and(|(ident, _)| ident.unraw() == "path")
        {
            return Some("a #[path] attribute");
        }
        cursor = next;
    }
    None
}

/// The attributes inside a macro's tokens, `#[...]` or `#![...]` at any
/// depth, which only its expansion applies. A `#` before any other group
/// that parses as an attribute counts too, which errs toward reporting.
pub fn macro_attributes(mac: &Macro) -> Vec<Meta> {
    let mut found = Vec::new();
    attributes_in(TokenBuffer::new2(mac.tokens.clone()).begin(), &mut found);
    found
}

fn attributes_in(mut cursor: Cursor<'_>, found: &mut Vec<Meta>) {
    while let Some((_, next)) = cursor.token_tree() {
        if let Some((inside, ..)) = cursor.any_group() {
            attributes_in(inside, found);
        }
        if let Some((_, after)) = cursor.punct().filter(|(punct, _)| punct.as_char() == '#') {
            let after = after
                .punct()
                .filter(|(punct, _)| punct.as_char() == '!')
                .map_or(after, |(_, after)| after);
            if let Some((inside, ..)) = after.any_group()
                && let Ok(meta) = syn::parse2::<Meta>(inside.token_stream())
            {
                found.push(meta);
            }
        }
        cursor = next;
    }
}

/// Whether `path` is the identifier `name`, raw or not: rustc reads `r#path`
/// as `path` wherever it names an attribute or a cfg.
pub fn is_ident(path: &syn::Path, name: &str) -> bool {
    path.get_ident().is_some_and(|ident| ident.unraw() == name)
}

/// The first `#[path = "..."]` value, which is the one rustc takes.
fn path_literal(attributes: &[Attribute], name: &str) -> Result<Option<String>, ModuleDeclareError> {
    let Some(attribute) = attributes.iter().find(|attribute| is_ident(attribute.path(), "path")) else {
        return Ok(None);
    };
    match &attribute.meta {
        Meta::NameValue(MetaNameValue {
            value: Expr::Lit(ExprLit {
                lit: Lit::Str(literal), ..
            }),
            ..
        }) => Ok(Some(literal.value())),
        _ => Err(ModuleDeclareError::NonLiteralPath { name: name.to_owned() }),
    }
}

/// Whether a `cfg_attr` attribute sets `path`, at any nesting depth.
fn sets_path_conditionally(attribute: &Attribute) -> bool {
    is_ident(attribute.path(), "cfg_attr") && names_path(&attribute.meta)
}

fn names_path(meta: &Meta) -> bool {
    match meta {
        Meta::NameValue(value) => is_ident(&value.path, "path"),
        Meta::List(list) if is_ident(&list.path, "cfg_attr") => list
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

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

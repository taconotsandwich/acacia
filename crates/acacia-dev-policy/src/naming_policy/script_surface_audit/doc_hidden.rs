//! Rule 7 (`rust.script-doc-hidden`): no `#[doc(hidden)]` on a script-exported
//! item outside `pub mod __private`.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use acacia_dev_support::git_source_files;
use syn::visit::{self, Visit};
use syn::{Attribute, Fields, File, ImplItem, Item, ItemMod, TraitItem, Type, Visibility};

use super::super::Violation;
use super::super::script_module::ScriptModuleInfo;
use super::RULE_DOC_HIDDEN;

/// Rule 7: check every workspace script crate's source files for
/// `#[doc(hidden)]` on script-exported items outside `pub mod __private`.
pub fn check_doc_hidden_workspace(root: &Path, script_crates: &[ScriptModuleInfo]) -> Result<Vec<Violation>, String> {
    let mut violations = Vec::new();
    for info in script_crates {
        let prefix = format!("crates/{}/src", info.crate_dir);
        let pattern = format!("{prefix}/**/*.rs");
        let top_pattern = format!("{prefix}/*.rs");
        let files = git_source_files::enumerate(
            root,
            ["--", &top_pattern, &pattern],
            "list crate source files for doc(hidden) audit",
            "git returned a non-UTF-8 Rust source path",
            |command| command.output(),
            Some,
        )
        .map_err(|error| error.to_string())?;

        let mut sources = Vec::new();
        for rel in files {
            if is_private_module_file(&rel) {
                continue;
            }
            let path = root.join(&rel);
            let Ok(source) = fs::read_to_string(&path) else {
                continue;
            };
            if source.contains("doc(") || source.contains("doc (") {
                sources.push((rel, source));
            }
        }
        violations.extend(check_doc_hidden_sources(&info.package, &info.exported_names, &sources));
    }
    Ok(violations)
}

/// Rule 7 on an in-memory set of `(file_path, source_text)` pairs for a single
/// script crate.
pub fn check_doc_hidden_sources(
    _package: &str,
    exported_names: &BTreeSet<String>,
    sources: &[(String, String)],
) -> Vec<Violation> {
    let mut violations = Vec::new();
    for (file, source) in sources {
        if is_private_module_file(file) {
            continue;
        }
        let Ok(parsed) = syn::parse_file(source) else {
            continue;
        };
        let mut visitor = DocHiddenVisitor {
            file,
            exported_names,
            in_private_mod: false,
            in_script_mod: false,
            violations: &mut violations,
        };
        visitor.visit_file(&parsed);
    }
    violations
}

fn is_private_module_file(path: &str) -> bool {
    path.ends_with("/__private.rs")
        || path == "__private.rs"
        || path.contains("/__private/")
        || path.starts_with("__private/")
}

fn has_doc_hidden(attrs: &[Attribute]) -> bool {
    for attr in attrs {
        if !attr.path().is_ident("doc") {
            continue;
        }
        let mut found = false;
        let _ = attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("hidden") {
                found = true;
            } else if meta.input.peek(syn::Token![=]) {
                let _ = meta.value()?.parse::<syn::Expr>()?;
            } else if meta.input.peek(syn::token::Paren) {
                let content;
                syn::parenthesized!(content in meta.input);
                let _ = content.step(|cursor| {
                    let mut rest = *cursor;
                    while let Some((_, next)) = rest.token_tree() {
                        rest = next;
                    }
                    Ok(((), rest))
                });
            }
            Ok(())
        });
        if found {
            return true;
        }
    }
    false
}

fn is_cfg_test(attrs: &[Attribute]) -> bool {
    for attr in attrs {
        if !attr.path().is_ident("cfg") {
            continue;
        }
        let mut found = false;
        let _ = attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("test") {
                found = true;
            }
            Ok(())
        });
        if found {
            return true;
        }
    }
    false
}

struct DocHiddenVisitor<'a> {
    file: &'a str,
    exported_names: &'a BTreeSet<String>,
    in_private_mod: bool,
    in_script_mod: bool,
    violations: &'a mut Vec<Violation>,
}

impl DocHiddenVisitor<'_> {
    fn record(&mut self, subject: String) {
        self.violations.push(Violation {
            rule: RULE_DOC_HIDDEN,
            location: self.file.to_owned(),
            subject,
            message: "`#[doc(hidden)]` is forbidden on script-exported items outside `pub mod __private`".to_owned(),
        });
    }

    fn is_script_item(&self, vis: &Visibility, name: &str) -> bool {
        matches!(vis, Visibility::Public(_)) && (self.in_script_mod || self.exported_names.contains(name))
    }
}

impl<'ast> Visit<'ast> for DocHiddenVisitor<'_> {
    fn visit_file(&mut self, file: &'ast File) {
        visit::visit_file(self, file);
    }

    fn visit_item_mod(&mut self, item: &'ast ItemMod) {
        if is_cfg_test(&item.attrs) {
            return;
        }
        let mod_name = item.ident.to_string();
        if mod_name == "__private" {
            let prev = self.in_private_mod;
            self.in_private_mod = true;
            visit::visit_item_mod(self, item);
            self.in_private_mod = prev;
            return;
        }
        if self.in_private_mod {
            return;
        }
        let is_script = mod_name == "script" && matches!(item.vis, Visibility::Public(_));
        if has_doc_hidden(&item.attrs) && (is_script || self.in_script_mod || self.exported_names.contains(&mod_name)) {
            self.record(format!("mod {mod_name}"));
        }
        let prev_script = self.in_script_mod;
        if is_script {
            self.in_script_mod = true;
        }
        visit::visit_item_mod(self, item);
        self.in_script_mod = prev_script;
    }

    fn visit_item(&mut self, item: &'ast Item) {
        if self.in_private_mod {
            return;
        }
        match item {
            Item::Struct(s) => {
                let name = s.ident.to_string();
                if self.is_script_item(&s.vis, &name) {
                    if has_doc_hidden(&s.attrs) {
                        self.record(name.clone());
                    }
                    if let Fields::Named(fields) = &s.fields {
                        for field in &fields.named {
                            if matches!(field.vis, Visibility::Public(_))
                                && has_doc_hidden(&field.attrs)
                                && let Some(ident) = &field.ident
                            {
                                self.record(format!("{name}::{ident}"));
                            }
                        }
                    } else if let Fields::Unnamed(fields) = &s.fields {
                        for (idx, field) in fields.unnamed.iter().enumerate() {
                            if matches!(field.vis, Visibility::Public(_)) && has_doc_hidden(&field.attrs) {
                                self.record(format!("{name}::{idx}"));
                            }
                        }
                    }
                }
            }
            Item::Enum(e) => {
                let name = e.ident.to_string();
                if self.is_script_item(&e.vis, &name) {
                    if has_doc_hidden(&e.attrs) {
                        self.record(name.clone());
                    }
                    for variant in &e.variants {
                        let vname = variant.ident.to_string();
                        if has_doc_hidden(&variant.attrs) {
                            self.record(format!("{name}::{vname}"));
                        }
                        for field in &variant.fields {
                            if has_doc_hidden(&field.attrs) {
                                let fname = field
                                    .ident
                                    .as_ref()
                                    .map_or_else(|| "field".to_owned(), ToString::to_string);
                                self.record(format!("{name}::{vname}::{fname}"));
                            }
                        }
                    }
                }
            }
            Item::Union(u) => {
                let name = u.ident.to_string();
                if self.is_script_item(&u.vis, &name) && has_doc_hidden(&u.attrs) {
                    self.record(name);
                }
            }
            Item::Trait(t) => {
                let name = t.ident.to_string();
                if self.is_script_item(&t.vis, &name) {
                    if has_doc_hidden(&t.attrs) {
                        self.record(name.clone());
                    }
                    for trait_item in &t.items {
                        match trait_item {
                            TraitItem::Fn(f) if has_doc_hidden(&f.attrs) => {
                                self.record(format!("{name}::{}", f.sig.ident));
                            }
                            TraitItem::Const(c) if has_doc_hidden(&c.attrs) => {
                                self.record(format!("{name}::{}", c.ident));
                            }
                            TraitItem::Type(ty) if has_doc_hidden(&ty.attrs) => {
                                self.record(format!("{name}::{}", ty.ident));
                            }
                            _ => {}
                        }
                    }
                }
            }
            Item::Type(ty) => {
                let name = ty.ident.to_string();
                if self.is_script_item(&ty.vis, &name) && has_doc_hidden(&ty.attrs) {
                    self.record(name);
                }
            }
            Item::Fn(f) => {
                let name = f.sig.ident.to_string();
                if self.is_script_item(&f.vis, &name) && has_doc_hidden(&f.attrs) {
                    self.record(name);
                }
            }
            Item::Const(c) => {
                let name = c.ident.to_string();
                if self.is_script_item(&c.vis, &name) && has_doc_hidden(&c.attrs) {
                    self.record(name);
                }
            }
            Item::Static(s) => {
                let name = s.ident.to_string();
                if self.is_script_item(&s.vis, &name) && has_doc_hidden(&s.attrs) {
                    self.record(name);
                }
            }
            Item::Use(u) if self.in_script_mod && matches!(u.vis, Visibility::Public(_)) => {
                if has_doc_hidden(&u.attrs) {
                    self.record("pub use in script".to_owned());
                }
            }
            Item::Impl(imp) if imp.trait_.is_none() => {
                if let Type::Path(tp) = imp.self_ty.as_ref()
                    && let Some(seg) = tp.path.segments.last()
                {
                    let owner = seg.ident.to_string();
                    if self.exported_names.contains(&owner) {
                        for impl_item in &imp.items {
                            match impl_item {
                                ImplItem::Fn(f)
                                    if matches!(f.vis, Visibility::Public(_)) && has_doc_hidden(&f.attrs) =>
                                {
                                    self.record(format!("{owner}::{}", f.sig.ident));
                                }
                                ImplItem::Const(c)
                                    if matches!(c.vis, Visibility::Public(_)) && has_doc_hidden(&c.attrs) =>
                                {
                                    self.record(format!("{owner}::{}", c.ident));
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        visit::visit_item(self, item);
    }
}

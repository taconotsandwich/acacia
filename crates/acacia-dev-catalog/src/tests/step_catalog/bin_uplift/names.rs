//! The names an item's body uses: the paths it names, the methods and macros
//! it calls and the string literals it holds, read from its syntax and, inside
//! a macro call, from its tokens.

use std::collections::{BTreeMap, BTreeSet};

use crate::cargo_inventory::{FeaturePredicate, attribute_gate};
use syn::buffer::{Cursor, TokenBuffer};
use syn::visit::{self, Visit};
use syn::{Lit, Pat, UseTree};
#[path = "call_syntax.rs"]
pub(super) mod call_syntax;
#[path = "directory_syntax.rs"]
mod directory_syntax;
#[path = "process_syntax.rs"]
pub(super) mod process_syntax;
#[path = "selection.rs"]
mod selection;
#[path = "vector_tracking.rs"]
mod vector_tracking;
use vector_tracking::Vector;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Argument {
    Process(Vec<String>),
    Parameter(usize),
    StringAsStr { value: Box<Argument>, owner: Vec<String> },
}

#[derive(Clone, Debug)]
pub(super) struct Call {
    pub(super) path: Vec<String>,
    pub(super) process_arguments: BTreeMap<usize, Vec<String>>,
}

/// What an item's body names. Only a proven first-argument dispatch may
/// select literal match arms; state and unsupported matches keep their union.
#[derive(Clone, Debug, Default)]
pub(super) struct Names {
    pub(super) paths: BTreeSet<Vec<String>>,
    /// The paths it uses as values, such as a unit variant, apart from those
    /// a pattern tests.
    pub(super) values: BTreeSet<Vec<String>>,
    /// Each `match` that maps every variant it tests to a string literal, as
    /// (variant path, string).
    pub(super) variants: Vec<(Vec<String>, String)>,
    pub(super) references: BTreeMap<Vec<String>, usize>,
    pub(super) calls: Vec<Call>,
    pub(super) local_items: bool,
    pub(super) local_bindings: BTreeSet<String>,
    pub(super) binding_patterns_unknown: bool,
    pub(super) directories: Vec<directory_syntax::Directory>,
    pub(super) process: Option<process_syntax::Function>,
    pub(super) feature_gate: Option<FeaturePredicate>,
    pub(super) feature_conditional: bool,
    pub(super) feature_unknown: bool,
    pub(super) call_arity: Option<usize>,
    pub(super) method_syntax_unknown: bool,
    pub(super) methods: BTreeMap<String, BTreeSet<Option<usize>>>,
    pub(super) macros: BTreeSet<Vec<String>>,
    /// In source order, so a flag and its value stay together.
    pub(super) literals: Vec<String>,
    /// The program each `Command::new` names: its string literal, or empty
    /// for any other expression.
    pub(super) spawns: Vec<String>,
    /// Each literal-dispatching `match`: its arms as (literals, body), an
    /// arm that tests no literal with none.
    pub(super) matches: Vec<StringMatch>,
    /// The variables `env!` and `option_env!` read while the crate compiles.
    pub(super) envs: BTreeSet<String>,
    /// The string constants declared inside the body, by name.
    pub(super) consts: BTreeMap<String, String>,
}

#[derive(Clone, Debug)]
pub(super) struct StringMatch {
    first_argument: Option<Argument>,
    arms: Vec<(Vec<String>, Names)>,
}

impl Names {
    pub(super) fn of(visit: impl FnOnce(&mut Collector)) -> Names {
        let mut collector = Collector::default();
        visit(&mut collector);
        collector.names
    }

    fn take_bindings(&mut self, other: Names) {
        self.local_bindings.extend(other.local_bindings);
        self.method_syntax_unknown |= other.method_syntax_unknown;
        self.feature_unknown |= other.feature_unknown;
        self.binding_patterns_unknown |= other.binding_patterns_unknown;
    }

    /// The string each variant names in a `match` of this body, or of one of
    /// its arms, that maps every variant it tests to one, keyed as
    /// [`variant_key`] keys it.
    pub(super) fn variant_names(
        &self,
        owner: Option<&String>,
        found: &mut BTreeMap<(String, String), BTreeSet<String>>,
    ) {
        for (path, name) in &self.variants {
            if let Some(key) = variant_key(path, owner) {
                found.entry(key).or_default().insert(name.clone());
            }
        }
        for branch in &self.matches {
            for (_, names) in &branch.arms {
                names.variant_names(owner, found);
            }
        }
    }

    /// Every literal an arm of one of its `match`es tests, in arms too.
    pub(super) fn arm_literals(&self, found: &mut BTreeSet<String>) {
        for branch in &self.matches {
            for (literals, names) in &branch.arms {
                if branch.first_argument.is_some() {
                    found.extend(literals.iter().cloned());
                }
                names.arm_literals(found);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Collector {
    names: Names,
    arguments: BTreeMap<String, Argument>,
    vectors: BTreeMap<String, Vector>,
    bindings: BTreeSet<String>,
}

impl Collector {
    /// A block a `#[cfg]` gates, read as the one arm of a `match` that
    /// tests no literal: a build whose features fail the gate never runs it.
    fn gated_block(&mut self, block: &syn::ExprBlock) {
        let names = Names::of(|collector| {
            collector.names.feature_conditional = true;
            for attribute in &block.attrs {
                collector.visit_attribute(attribute);
            }
            collector.names.feature_gate =
                attribute_gate(block.attrs.iter(), std::path::Path::new("<source reach>"), "block")
                    .ok()
                    .flatten();
            collector.vectors = self.vectors.clone();
            collector.bindings = self.bindings.clone();
            collector.visit_block(&block.block);
        });
        self.names.matches.push(StringMatch {
            first_argument: None,
            arms: vec![(Vec::new(), names)],
        });
        self.vectors.clear();
    }
}

impl Names {
    pub(super) fn argument_origins(&self, origins: &mut BTreeSet<Argument>) {
        for branch in &self.matches {
            origins.extend(branch.first_argument.iter().cloned());
            for (_, names) in &branch.arms {
                names.argument_origins(origins);
            }
        }
    }
}

fn one(args: &syn::punctuated::Punctuated<syn::Expr, syn::Token![,]>) -> bool {
    matches!(args.first(), Some(syn::Expr::Lit(syn::ExprLit { lit: Lit::Int(value), .. }))
        if args.len() == 1 && value.base10_parse::<u32>().ok() == Some(1))
}

pub(super) fn logical_name(name: &str) -> &str {
    name.strip_prefix("r#").unwrap_or(name)
}

fn segments(path: &syn::Path) -> Vec<String> {
    path.segments.iter().map(|segment| segment.ident.to_string()).collect()
}

/// The string literals a pattern is made of: `"a"`, `"a" | "b"` or
/// `Some("a")`, and none for any other pattern.
fn literal_pattern(pattern: &Pat) -> Option<Vec<String>> {
    match pattern {
        Pat::Lit(literal) => match &literal.lit {
            Lit::Str(text) => Some(vec![text.value()]),
            _ => None,
        },
        Pat::Or(or) => {
            let mut literals = Vec::new();
            for case in &or.cases {
                literals.extend(literal_pattern(case)?);
            }
            Some(literals)
        }
        Pat::TupleStruct(some) if some.path.is_ident("Some") && some.elems.len() == 1 => {
            literal_pattern(&some.elems[0])
        }
        _ => None,
    }
}

/// The type and variant a path of two segments or more names, with `Self`
/// standing for `owner`, the type of the item that holds it.
pub(super) fn variant_key(path: &[String], owner: Option<&String>) -> Option<(String, String)> {
    let [.., kind, variant] = path else {
        return None;
    };
    let kind = if kind == "Self" { owner?.clone() } else { kind.clone() };
    Some((kind, variant.clone()))
}

/// The arms of a `match` that names a string for each variant it tests:
/// every arm a variant path, or several, with no guard and a string literal
/// for its body. Any other `match` names none.
fn variant_names(expr: &syn::ExprMatch) -> Vec<(Vec<String>, String)> {
    let mut found = Vec::new();
    for arm in &expr.arms {
        let syn::Expr::Lit(syn::ExprLit {
            lit: Lit::Str(text), ..
        }) = &*arm.body
        else {
            return Vec::new();
        };
        let (pattern, guard) = arm_pattern(arm);
        let cases = match pattern {
            Pat::Or(or) => or.cases.iter().collect::<Vec<_>>(),
            pattern => vec![pattern],
        };
        for case in cases {
            match case {
                Pat::Path(path) if guard.is_none() && path.qself.is_none() => {
                    found.push((segments(&path.path), text.value()));
                }
                _ => return Vec::new(),
            }
        }
    }
    found
}

/// A match arm's pattern and, apart from it, the guard syn parses into it.
fn arm_pattern(arm: &syn::Arm) -> (&Pat, Option<&syn::Expr>) {
    match &arm.pat {
        Pat::Guard(guarded) => (&guarded.pat, Some(&guarded.guard)),
        pattern => (pattern, None),
    }
}

impl<'ast> Visit<'ast> for Collector {
    fn visit_attribute(&mut self, attribute: &'ast syn::Attribute) {
        self.names.method_syntax_unknown = true;
        self.names.feature_unknown |= !attribute.path().is_ident("cfg")
            || attribute_gate([attribute], std::path::Path::new("<source reach>"), "attribute").is_err();
        visit::visit_attribute(self, attribute);
    }

    fn visit_pat_ident(&mut self, pattern: &'ast syn::PatIdent) {
        self.names
            .local_bindings
            .insert(logical_name(&pattern.ident.to_string()).to_owned());
        visit::visit_pat_ident(self, pattern);
    }

    fn visit_pat(&mut self, pattern: &'ast Pat) {
        self.names.binding_patterns_unknown |= matches!(pattern, Pat::Macro(_) | Pat::Verbatim(_));
        match pattern {
            // A path a pattern tests is no value the body uses.
            Pat::Path(path) => visit::visit_expr_path(self, path),
            pattern => visit::visit_pat(self, pattern),
        }
    }

    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        self.names.values.insert(segments(&path.path));
        visit::visit_expr_path(self, path);
    }

    fn visit_block(&mut self, block: &'ast syn::Block) {
        let (arguments, bindings, vectors) = (self.arguments.clone(), self.bindings.clone(), self.vectors.clone());
        visit::visit_block(self, block);
        self.arguments = arguments;
        self.bindings = bindings;
        self.vectors = vectors
            .into_iter()
            .filter(|(name, origin)| self.vectors.get(name) == Some(origin))
            .collect();
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        let known = local.init.as_ref().and_then(|init| self.first_argument(&init.expr));
        let vector = local.init.as_ref().and_then(|init| self.vector(&init.expr));
        visit::visit_local(self, local);
        let Some(binding) = vector_tracking::binding(&local.pat) else {
            self.arguments.clear();
            self.vectors.clear();
            return;
        };
        let name = binding.ident.to_string();
        self.arguments.remove(&name);
        self.vectors.remove(&name);
        if self.bindings.insert(name.clone())
            && binding.mutability.is_none()
            && binding.by_ref.is_none()
            && binding.subpat.is_none()
        {
            if let Some(origin) = known {
                self.arguments.insert(name.clone(), origin);
            }
            if let Some(origin) = vector {
                self.vectors.insert(name, origin);
            }
        }
    }

    fn visit_item(&mut self, item: &'ast syn::Item) {
        self.names.local_items = true;
        let (arguments, bindings, vectors) = (
            std::mem::take(&mut self.arguments),
            std::mem::take(&mut self.bindings),
            std::mem::take(&mut self.vectors),
        );
        visit::visit_item(self, item);
        self.arguments = arguments;
        self.bindings = bindings;
        self.vectors = vectors;
    }

    fn visit_expr(&mut self, expression: &'ast syn::Expr) {
        if let syn::Expr::Block(block) = expression
            && !block.attrs.is_empty()
            && block.attrs.iter().all(|attribute| attribute.path().is_ident("cfg"))
        {
            self.gated_block(block);
            return;
        }
        self.names.method_syntax_unknown |= matches!(expression, syn::Expr::Verbatim(_));
        if matches!(
            expression,
            syn::Expr::Assign(_)
                | syn::Expr::Binary(syn::ExprBinary {
                    op: syn::BinOp::AddAssign(_) | syn::BinOp::SubAssign(_),
                    ..
                })
        ) || matches!(expression, syn::Expr::Reference(value) if value.mutability.is_some())
        {
            self.vectors.clear();
        }
        if matches!(
            expression,
            syn::Expr::Closure(_)
                | syn::Expr::ForLoop(_)
                | syn::Expr::If(_)
                | syn::Expr::While(_)
                | syn::Expr::Loop(_)
                | syn::Expr::Unsafe(_)
        ) {
            let arguments = std::mem::take(&mut self.arguments);
            self.vectors.clear();
            visit::visit_expr(self, expression);
            self.arguments = arguments;
        } else {
            visit::visit_expr(self, expression);
        }
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        let path_segments = segments(path);
        *self.names.references.entry(path_segments.clone()).or_default() += 1;
        self.names.paths.insert(path_segments);
        visit::visit_path(self, path);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.names
            .methods
            .entry(call.method.to_string())
            .or_default()
            .insert(Some(call.args.len()));
        let vector_receiver = self.vector(&call.receiver).is_some();
        // A path only the folder of is used names no file in that folder.
        let folder = (call.method == "parent" && call.args.is_empty()).then(|| self.names.values.clone());
        visit::visit_expr_method_call(self, call);
        if let Some(values) = folder {
            self.names.values = values;
        }
        if vector_receiver
            && !matches!(
                call.method.to_string().as_str(),
                "first" | "get" | "len" | "is_empty" | "as_slice" | "iter" | "clone"
            )
        {
            self.vectors.clear();
        }
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(function) = &*call.func {
            let process_arguments = call
                .args
                .iter()
                .enumerate()
                .filter_map(|(at, arg)| match self.vector(arg) {
                    Some(Vector::Process(path)) => Some((at, path)),
                    _ => None,
                })
                .collect();
            self.names.calls.push(Call {
                path: segments(&function.path),
                process_arguments,
            });
            if spawns(&segments(&function.path)) {
                let program = match call.args.first() {
                    Some(syn::Expr::Lit(syn::ExprLit {
                        lit: Lit::Str(text), ..
                    })) => text.value(),
                    _ => String::new(),
                };
                self.names.spawns.push(program);
            }
        }
        visit::visit_expr_call(self, call);
        self.vectors.clear();
    }

    /// `..Default::default()` builds a value of the struct the literal names,
    /// so it calls that type's `default` and no other type's.
    fn visit_expr_struct(&mut self, expr: &'ast syn::ExprStruct) {
        if !expr.rest.as_deref().is_some_and(default_call) {
            visit::visit_expr_struct(self, expr);
            return;
        }
        for attribute in &expr.attrs {
            self.visit_attribute(attribute);
        }
        if let Some(qself) = &expr.qself {
            self.visit_qself(qself);
        }
        self.visit_path(&expr.path);
        for field in &expr.fields {
            self.visit_field_value(field);
        }
        let mut path = segments(&expr.path);
        path.push("default".to_owned());
        *self.names.references.entry(path.clone()).or_default() += 1;
        self.names.paths.insert(path.clone());
        self.names.calls.push(Call {
            path,
            process_arguments: BTreeMap::new(),
        });
        self.vectors.clear();
    }

    fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
        if let syn::Expr::Lit(syn::ExprLit {
            lit: Lit::Str(text), ..
        }) = &*item.expr
        {
            self.names.consts.insert(item.ident.to_string(), text.value());
        }
        visit::visit_item_const(self, item);
    }

    fn visit_lit_str(&mut self, literal: &'ast syn::LitStr) {
        self.names.literals.push(literal.value());
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let path = segments(&mac.path);
        let buffer = TokenBuffer::new2(mac.tokens.clone());
        if reads_env(&path) {
            self.names.envs.extend(first_literal(buffer.begin()));
        }
        self.names.macros.insert(path);
        tokens(buffer.begin(), &mut self.names);
        // Unsupported macro expansion may bind or shadow a local.
        self.arguments.clear();
        self.vectors.clear();
    }

    /// A `use` inside a body names what it imports.
    fn visit_item_use(&mut self, declaration: &'ast syn::ItemUse) {
        let mut uses = Vec::new();
        flatten(&declaration.tree, &mut Vec::new(), &mut uses);
        self.names.paths.extend(uses.into_iter().map(|(_, path)| path));
    }

    fn visit_expr_match(&mut self, expr: &'ast syn::ExprMatch) {
        for attribute in &expr.attrs {
            self.visit_attribute(attribute);
        }
        self.names.variants.extend(variant_names(expr));
        if !expr
            .arms
            .iter()
            .any(|arm| literal_pattern(arm_pattern(arm).0).is_some() || !arm.attrs.is_empty())
        {
            visit::visit_expr_match(self, expr);
            return;
        }
        let first_argument = self.first_argument(&expr.expr).filter(|_| {
            expr.arms.iter().enumerate().all(|(at, arm)| {
                let (pattern, guard) = arm_pattern(arm);
                guard.is_none()
                    && (literal_pattern(pattern).is_some()
                        || (at + 1 == expr.arms.len()
                            && matches!(pattern, Pat::Wild(_) | Pat::Ident(syn::PatIdent { subpat: None, .. }))))
            })
        });
        self.visit_expr(&expr.expr);
        let mut arms = Vec::new();
        for arm in &expr.arms {
            let (pattern, guard) = arm_pattern(arm);
            let names = Names::of(|collector| {
                collector.names.feature_conditional = !arm.attrs.is_empty();
                for attribute in &arm.attrs {
                    collector.visit_attribute(attribute);
                }
                if arm.attrs.iter().all(|attribute| attribute.path().is_ident("cfg")) {
                    collector.names.feature_gate =
                        attribute_gate(arm.attrs.iter(), std::path::Path::new("<source reach>"), "match arm")
                            .ok()
                            .flatten();
                }
                collector
                    .names
                    .take_bindings(Names::of(|bindings| bindings.visit_pat(pattern)));
                collector.vectors = self.vectors.clone();
                collector.bindings = self.bindings.clone();
                if let Some(guard) = guard {
                    collector.visit_expr(guard);
                }
                collector.visit_expr(&arm.body);
            });
            arms.push((literal_pattern(pattern).unwrap_or_default(), names));
        }
        self.names.matches.push(StringMatch { first_argument, arms });
        self.vectors.clear();
    }
}

/// Whether `expr` is `Default::default()`, by that path or the standard
/// library's full one.
fn default_call(expr: &syn::Expr) -> bool {
    let syn::Expr::Call(call) = expr else {
        return false;
    };
    let syn::Expr::Path(function) = &*call.func else {
        return false;
    };
    let path = segments(&function.path);
    call.args.is_empty()
        && function.qself.is_none()
        && (path == ["Default", "default"]
            || path == ["std", "default", "Default", "default"]
            || path == ["core", "default", "Default", "default"])
}

/// Whether a call to `path` starts a process: `Command::new`.
fn spawns(path: &[String]) -> bool {
    path.ends_with(&["Command".to_owned(), "new".to_owned()])
}

/// Whether the macro `path` reads a variable while the crate compiles.
fn reads_env(path: &[String]) -> bool {
    path.last().is_some_and(|last| last == "env" || last == "option_env")
}

/// The string literal a token stream starts with.
fn first_literal(cursor: Cursor<'_>) -> Option<String> {
    let (literal, _) = cursor.literal()?;
    match Lit::new(literal) {
        Lit::Str(text) => Some(text.value()),
        _ => None,
    }
}

/// Reads a macro's tokens: `a::b` is a path, `.m` a method, `m!` a macro and
/// a string literal a literal, at any depth of groups; `Command::new(..)` is
/// a spawn of its leading literal.
fn tokens(mut cursor: Cursor<'_>, names: &mut Names) {
    let mut path: Vec<String> = Vec::new();
    let mut separated = false;
    let mut after_dot = false;
    // Whether the group that follows is an `env!` call's.
    let mut reading = false;
    let flush = |path: &mut Vec<String>,
                 names: &mut Names,
                 reading: &mut bool,
                 bang: bool,
                 method: bool,
                 arity: Option<usize>| {
        if path.is_empty() {
            return;
        }
        let taken = std::mem::take(path);
        if bang {
            *reading = reads_env(&taken);
            names.macros.insert(taken);
        } else if method && taken.len() == 1 {
            names.methods.entry(taken[0].clone()).or_default().insert(arity);
        } else {
            *names.references.entry(taken.clone()).or_default() += 1;
            names.values.insert(taken.clone());
            names.paths.insert(taken);
        }
    };
    let mut method = false;
    while !cursor.eof() {
        if let Some((ident, next)) = cursor.ident() {
            if !path.is_empty() && !separated {
                flush(&mut path, names, &mut reading, false, method, None);
                method = false;
            }
            if path.is_empty() {
                method = after_dot;
            }
            path.push(ident.to_string());
            separated = false;
            after_dot = false;
            cursor = next;
        } else if let Some((punct, next)) = cursor.punct() {
            names.method_syntax_unknown |= matches!(punct.as_char(), '!' | '#');
            let colon = punct.as_char() == ':';
            let pair = colon && next.punct().is_some_and(|(second, _)| second.as_char() == ':');
            if pair && !path.is_empty() {
                separated = true;
                cursor = next.punct().map_or(next, |(_, after)| after);
                continue;
            }
            flush(&mut path, names, &mut reading, punct.as_char() == '!', method, None);
            method = false;
            separated = false;
            after_dot = punct.as_char() == '.';
            cursor = if pair {
                next.punct().map_or(next, |(_, after)| after)
            } else {
                next
            };
        } else if let Some((literal, next)) = cursor.literal() {
            flush(&mut path, names, &mut reading, false, method, None);
            method = false;
            if let Lit::Str(text) = Lit::new(literal) {
                names.literals.push(text.value());
            }
            after_dot = false;
            cursor = next;
        } else if let Some((inside, _, _, next)) = cursor.any_group() {
            if std::mem::take(&mut reading) {
                names.envs.extend(first_literal(inside));
            }
            if spawns(&path) {
                let program = inside
                    .literal()
                    .and_then(|(literal, _)| match Lit::new(literal) {
                        Lit::Str(text) => Some(text.value()),
                        _ => None,
                    })
                    .unwrap_or_default();
                names.spawns.push(program);
            }
            flush(
                &mut path,
                names,
                &mut reading,
                false,
                method,
                call_syntax::empty_arguments(cursor),
            );
            method = false;
            after_dot = false;
            tokens(inside, names);
            cursor = next;
        } else {
            match cursor.token_tree() {
                Some((_, next)) => {
                    flush(&mut path, names, &mut reading, false, method, None);
                    method = false;
                    after_dot = false;
                    cursor = next;
                }
                _ => {
                    break;
                }
            }
        }
    }
    flush(&mut path, names, &mut reading, false, method, None);
}

/// A `use` tree's imports as (local name, path), a glob as (`*`, path).
pub(super) fn flatten(tree: &UseTree, prefix: &mut Vec<String>, uses: &mut Vec<(String, Vec<String>)>) {
    match tree {
        UseTree::Path(path) => {
            prefix.push(path.ident.to_string());
            flatten(&path.tree, prefix, uses);
            prefix.pop();
        }
        UseTree::Name(name) if name.ident == "self" => {
            if let Some(last) = prefix.last() {
                uses.push((last.clone(), prefix.clone()));
            }
        }
        UseTree::Name(name) => {
            let mut path = prefix.clone();
            path.push(name.ident.to_string());
            uses.push((name.ident.to_string(), path));
        }
        UseTree::Rename(rename) => {
            let mut path = prefix.clone();
            path.push(rename.ident.to_string());
            uses.push((rename.rename.to_string(), path));
        }
        UseTree::Glob(_) => uses.push(("*".to_owned(), prefix.clone())),
        UseTree::Group(group) => {
            for tree in &group.items {
                flatten(tree, prefix, uses);
            }
        }
    }
}

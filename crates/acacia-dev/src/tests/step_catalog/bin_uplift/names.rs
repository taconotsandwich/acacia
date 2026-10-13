//! The names an item's body uses: the paths it names, the methods and macros
//! it calls and the string literals it holds, read from its syntax and, inside
//! a macro call, from its tokens.

use std::collections::{BTreeMap, BTreeSet};

use syn::buffer::{Cursor, TokenBuffer};
use syn::visit::{self, Visit};
use syn::{Lit, Pat, UseTree};

/// What an item's body names. A `match` whose arms test string literals keeps
/// each arm apart, so a command line selects the arms it reaches.
#[derive(Clone, Debug, Default)]
pub(super) struct Names {
    pub(super) paths: BTreeSet<Vec<String>>,
    pub(super) methods: BTreeSet<String>,
    pub(super) macros: BTreeSet<Vec<String>>,
    /// In source order, so a flag and its value stay together.
    pub(super) literals: Vec<String>,
    /// The program each `Command::new` names: its string literal, or empty
    /// for any other expression.
    pub(super) spawns: Vec<String>,
    /// Each literal-dispatching `match`: its arms as (literals, body), an
    /// arm that tests no literal with none.
    pub(super) matches: Vec<Vec<(Vec<String>, Names)>>,
    /// The variables `env!` and `option_env!` read while the crate compiles.
    pub(super) envs: BTreeSet<String>,
    /// The string constants declared inside the body, by name.
    pub(super) consts: BTreeMap<String, String>,
}

impl Names {
    pub(super) fn of(visit: impl FnOnce(&mut Collector)) -> Names {
        let mut collector = Collector::default();
        visit(&mut collector);
        collector.names
    }

    /// These names and those of every arm that `words` selects. A word that
    /// is not a flag names a subcommand: in each `match`, the first such word
    /// an arm tests chooses that arm, and the words after it are its own
    /// arguments. A flag chooses every arm that tests it, as a loop over the
    /// flags would. A `match` no word chooses keeps every arm, the arms that
    /// test no literal among them.
    pub(super) fn selected(&self, words: &[String]) -> Vec<&Names> {
        let mut selected = vec![self];
        for arms in &self.matches {
            let first = words.iter().find(|word| {
                !word.starts_with('-') && arms.iter().any(|(literals, _)| literals.contains(word))
            });
            let chooses = |literal: &String| {
                if literal.starts_with('-') {
                    words.contains(literal)
                } else {
                    Some(literal) == first
                }
            };
            let chosen = arms
                .iter()
                .filter(|(literals, _)| literals.iter().any(chooses))
                .collect::<Vec<_>>();
            let arms = if chosen.is_empty() {
                arms.iter().collect()
            } else {
                chosen
            };
            for (_, names) in arms {
                selected.extend(names.selected(words));
            }
        }
        selected
    }

    /// Every literal an arm of one of its `match`es tests, in arms too.
    pub(super) fn arm_literals(&self, found: &mut BTreeSet<String>) {
        for (literals, names) in self.matches.iter().flatten() {
            found.extend(literals.iter().cloned());
            names.arm_literals(found);
        }
    }
}

#[derive(Default)]
pub(super) struct Collector {
    names: Names,
}

fn segments(path: &syn::Path) -> Vec<String> {
    path.segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect()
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

impl<'ast> Visit<'ast> for Collector {
    fn visit_path(&mut self, path: &'ast syn::Path) {
        self.names.paths.insert(segments(path));
        visit::visit_path(self, path);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.names.methods.insert(call.method.to_string());
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(function) = &*call.func {
            if spawns(&segments(&function.path)) {
                let program = match call.args.first() {
                    Some(syn::Expr::Lit(syn::ExprLit {
                        lit: Lit::Str(text),
                        ..
                    })) => text.value(),
                    _ => String::new(),
                };
                self.names.spawns.push(program);
            }
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
        if let syn::Expr::Lit(syn::ExprLit {
            lit: Lit::Str(text),
            ..
        }) = &*item.expr
        {
            self.names
                .consts
                .insert(item.ident.to_string(), text.value());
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
    }

    /// A `use` inside a body names what it imports.
    fn visit_item_use(&mut self, declaration: &'ast syn::ItemUse) {
        let mut uses = Vec::new();
        flatten(&declaration.tree, &mut Vec::new(), &mut uses);
        self.names
            .paths
            .extend(uses.into_iter().map(|(_, path)| path));
    }

    fn visit_expr_match(&mut self, expr: &'ast syn::ExprMatch) {
        if !expr
            .arms
            .iter()
            .any(|arm| literal_pattern(&arm.pat).is_some())
        {
            visit::visit_expr_match(self, expr);
            return;
        }
        self.visit_expr(&expr.expr);
        let mut arms = Vec::new();
        for arm in &expr.arms {
            let names = Names::of(|collector| {
                if let Some((_, guard)) = &arm.guard {
                    collector.visit_expr(guard);
                }
                collector.visit_expr(&arm.body);
            });
            arms.push((literal_pattern(&arm.pat).unwrap_or_default(), names));
        }
        self.names.matches.push(arms);
    }
}

/// Whether a call to `path` starts a process: `Command::new`.
fn spawns(path: &[String]) -> bool {
    path.ends_with(&["Command".to_owned(), "new".to_owned()])
}

/// Whether the macro `path` reads a variable while the crate compiles.
fn reads_env(path: &[String]) -> bool {
    path.last()
        .is_some_and(|last| last == "env" || last == "option_env")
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
                 method: bool| {
        if path.is_empty() {
            return;
        }
        let taken = std::mem::take(path);
        if bang {
            *reading = reads_env(&taken);
            names.macros.insert(taken);
        } else if method && taken.len() == 1 {
            names.methods.extend(taken);
        } else {
            names.paths.insert(taken);
        }
    };
    let mut method = false;
    while !cursor.eof() {
        if let Some((ident, next)) = cursor.ident() {
            if !path.is_empty() && !separated {
                flush(&mut path, names, &mut reading, false, method);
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
            let colon = punct.as_char() == ':';
            let pair = colon
                && next
                    .punct()
                    .is_some_and(|(second, _)| second.as_char() == ':');
            if pair && !path.is_empty() {
                separated = true;
                cursor = next.punct().map_or(next, |(_, after)| after);
                continue;
            }
            flush(
                &mut path,
                names,
                &mut reading,
                punct.as_char() == '!',
                method,
            );
            method = false;
            separated = false;
            after_dot = punct.as_char() == '.';
            cursor = if pair {
                next.punct().map_or(next, |(_, after)| after)
            } else {
                next
            };
        } else if let Some((literal, next)) = cursor.literal() {
            flush(&mut path, names, &mut reading, false, method);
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
            flush(&mut path, names, &mut reading, false, method);
            method = false;
            after_dot = false;
            tokens(inside, names);
            cursor = next;
        } else if let Some((_, next)) = cursor.token_tree() {
            flush(&mut path, names, &mut reading, false, method);
            method = false;
            after_dot = false;
            cursor = next;
        } else {
            break;
        }
    }
    flush(&mut path, names, &mut reading, false, method);
}

/// A `use` tree's imports as (local name, path), a glob as (`*`, path).
pub(super) fn flatten(
    tree: &UseTree,
    prefix: &mut Vec<String>,
    uses: &mut Vec<(String, Vec<String>)>,
) {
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

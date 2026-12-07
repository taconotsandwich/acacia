use std::collections::BTreeSet;

use super::{Ignored, Test};
use syn::{Meta, Token, punctuated::Punctuated};

/// Only compiler attributes whose role is gating or diagnostics leave a
/// written API signature usable here. Unknown attribute expansion keeps union.
pub(super) fn unknown_api_attributes(attributes: &[syn::Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        !["cfg", "path", "doc", "allow", "warn", "deny", "forbid"]
            .iter()
            .any(|name| attribute.path().is_ident(name))
    })
}

/// How a function's attributes make it a test: an attribute whose last
/// segment is `test` names it as libtest does, and one that only contains
/// `test`, such as `#[test_case]` or `#[acacia_test]`, declares tests of its
/// own.
pub(super) fn test_attribute(attributes: &[syn::Attribute]) -> Option<Test> {
    let last = |attribute: &syn::Attribute| {
        attribute
            .path()
            .segments
            .last()
            .map(|last| last.ident.to_string())
            .unwrap_or_default()
    };
    let named = attributes.iter().any(|attribute| last(attribute) == "test");
    if !named && !attributes.iter().any(|attribute| last(attribute).contains("test")) {
        return None;
    }
    let ignored = if attributes.iter().any(|attribute| attribute.path().is_ident("ignore")) {
        Ignored::Always
    } else if attributes.iter().any(|attribute| {
        attribute.path().is_ident("cfg_attr")
            && attribute
                .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .is_ok_and(|metas| metas.iter().skip(1).any(|meta| meta.path().is_ident("ignore")))
    }) {
        Ignored::Sometimes
    } else {
        Ignored::Never
    };
    Some(Test { ignored, named })
}

/// A closed build script cannot add compiler cfg directives or read Cargo feature variables.
/// Imports, helpers, expansions and every unrecognized construct stay unknown.
pub(super) fn literal_build_script(file: &syn::File) -> bool {
    let [syn::Item::Fn(main)] = file.items.as_slice() else {
        return false;
    };
    file.attrs.is_empty()
        && main.attrs.is_empty()
        && main.sig.ident == "main"
        && matches!(main.vis, syn::Visibility::Inherited)
        && main.sig.inputs.is_empty()
        && main.sig.generics.params.is_empty()
        && main.sig.generics.where_clause.is_none()
        && main.sig.asyncness.is_none()
        && main.sig.constness.is_none()
        && matches!(main.sig.safety, syn::Safety::Default)
        && main.sig.abi.is_none()
        && main.sig.variadic.is_none()
        && matches!(main.sig.output, syn::ReturnType::Default)
        && neutral_block(&main.block, &BTreeSet::new())
}

fn plain_path(path: &syn::Path, expected: &[&str]) -> bool {
    path.segments.len() == expected.len()
        && path
            .segments
            .iter()
            .zip(expected)
            .all(|(part, name)| part.ident == *name && matches!(part.arguments, syn::PathArguments::None))
}

fn safe_str_literal(expression: &syn::Expr) -> Option<String> {
    let syn::Expr::Lit(value) = expression else {
        return None;
    };
    let syn::Lit::Str(literal) = &value.lit else {
        return None;
    };
    if !value.attrs.is_empty() {
        return None;
    }
    let text = literal.value();
    (!text.chars().any(char::is_control)).then_some(text)
}

fn literal_str(expression: &syn::Expr) -> bool {
    safe_str_literal(expression).is_some()
}

fn ident_pattern(pattern: &syn::Pat) -> Option<String> {
    let syn::Pat::Ident(ident) = pattern else {
        return None;
    };
    (ident.attrs.is_empty() && ident.by_ref.is_none() && ident.mutability.is_none() && ident.subpat.is_none())
        .then(|| ident.ident.to_string())
}

fn some_ident_pattern(pattern: &syn::Pat) -> Option<String> {
    let syn::Pat::TupleStruct(tuple) = pattern else {
        return None;
    };
    if !tuple.attrs.is_empty() || tuple.qself.is_some() || !plain_path(&tuple.path, &["Some"]) || tuple.elems.len() != 1
    {
        return None;
    }
    ident_pattern(&tuple.elems[0])
}

fn neutral_pure_expr(expression: &syn::Expr, locals: &BTreeSet<String>) -> bool {
    match expression {
        syn::Expr::Lit(lit) => {
            lit.attrs.is_empty() && !matches!(&lit.lit, syn::Lit::Str(s) if s.value().chars().any(char::is_control))
        }
        syn::Expr::Path(path) => {
            path.attrs.is_empty()
                && path.qself.is_none()
                && (path
                    .path
                    .get_ident()
                    .is_some_and(|ident| locals.contains(&ident.to_string()))
                    || plain_path(&path.path, &["None"]))
        }
        syn::Expr::Reference(reference) => {
            reference.attrs.is_empty() && reference.mutability.is_none() && neutral_pure_expr(&reference.expr, locals)
        }
        syn::Expr::Unary(unary) => {
            unary.attrs.is_empty() && matches!(unary.op, syn::UnOp::Not(_)) && neutral_pure_expr(&unary.expr, locals)
        }
        syn::Expr::Paren(paren) => paren.attrs.is_empty() && neutral_pure_expr(&paren.expr, locals),
        syn::Expr::Group(group) => group.attrs.is_empty() && neutral_pure_expr(&group.expr, locals),
        syn::Expr::Binary(binary) => {
            binary.attrs.is_empty()
                && matches!(
                    binary.op,
                    syn::BinOp::Eq(_) | syn::BinOp::Ne(_) | syn::BinOp::And(_) | syn::BinOp::Or(_)
                )
                && neutral_pure_expr(&binary.left, locals)
                && neutral_pure_expr(&binary.right, locals)
        }
        syn::Expr::Call(call) => {
            if !call.attrs.is_empty() {
                return false;
            }
            let syn::Expr::Path(func) = &*call.func else {
                return false;
            };
            if !func.attrs.is_empty() || func.qself.is_some() {
                return false;
            }
            if plain_path(&func.path, &["std", "env", "var"]) || plain_path(&func.path, &["std", "env", "var_os"]) {
                return call.args.len() == 1
                    && call
                        .args
                        .first()
                        .and_then(safe_str_literal)
                        .is_some_and(|name| !name.starts_with("CARGO_FEATURE_") && name != "CARGO_CFG_FEATURE");
            }
            if plain_path(&func.path, &["std", "env", "split_paths"]) {
                return call.args.len() == 1 && neutral_pure_expr(&call.args[0], locals);
            }
            (plain_path(&func.path, &["Ok"]) || plain_path(&func.path, &["Some"]))
                && call.args.len() == 1
                && neutral_pure_expr(&call.args[0], locals)
        }
        syn::Expr::MethodCall(call) => {
            call.attrs.is_empty()
                && call.turbofish.is_none()
                && matches!(
                    call.method.to_string().as_str(),
                    "as_deref" | "is_absolute" | "parent" | "is_some_and" | "join" | "is_dir" | "display"
                )
                && neutral_pure_expr(&call.receiver, locals)
                && call.args.iter().all(|arg| neutral_pure_expr(arg, locals))
        }
        syn::Expr::Closure(closure) => {
            if !closure.attrs.is_empty()
                || closure.lifetimes.is_some()
                || closure.constness.is_some()
                || closure.asyncness.is_some()
                || closure.capture.is_some()
                || !matches!(closure.output, syn::ReturnType::Default)
            {
                return false;
            }
            let mut body_locals = locals.clone();
            for input in &closure.inputs {
                let Some(name) = ident_pattern(input) else {
                    return false;
                };
                body_locals.insert(name);
            }
            neutral_pure_expr(&closure.body, &body_locals)
        }
        _ => false,
    }
}

fn neutral_output(output: &syn::Macro, locals: &BTreeSet<String>) -> bool {
    if !plain_path(&output.path, &["println"]) && !plain_path(&output.path, &["std", "println"]) {
        return false;
    }
    let Ok(args) = syn::parse::Parser::parse2(
        Punctuated::<syn::Expr, Token![,]>::parse_terminated,
        output.tokens.clone(),
    ) else {
        return false;
    };
    let Some(format_arg) = args.first() else {
        return false;
    };
    let Some(value) = safe_str_literal(format_arg) else {
        return false;
    };
    let Some(directive) = value.strip_prefix("cargo::").or_else(|| value.strip_prefix("cargo:")) else {
        return false;
    };
    match args.len() {
        1 => {
            !value.contains(['{', '}'])
                && ["rerun-if-env-changed=", "rustc-link-arg-bin="]
                    .iter()
                    .any(|prefix| directive.strip_prefix(prefix).is_some_and(|rest| !rest.is_empty()))
        }
        2 => {
            directive == "rustc-link-search=native={}" && !literal_str(&args[1]) && neutral_pure_expr(&args[1], locals)
        }
        _ => false,
    }
}

fn neutral_expression(expression: &syn::Expr, locals: &BTreeSet<String>) -> bool {
    match expression {
        syn::Expr::Macro(output) => output.attrs.is_empty() && neutral_output(&output.mac, locals),
        syn::Expr::Block(block) => {
            block.attrs.is_empty() && block.label.is_none() && neutral_block(&block.block, locals)
        }
        syn::Expr::If(branch) => {
            if !branch.attrs.is_empty() {
                return false;
            }
            let then_locals = if let syn::Expr::Let(binding) = &*branch.cond {
                let Some(name) = some_ident_pattern(&binding.pat) else {
                    return false;
                };
                if !binding.attrs.is_empty() || !neutral_pure_expr(&binding.expr, locals) {
                    return false;
                }
                let mut next = locals.clone();
                next.insert(name);
                next
            } else {
                if !neutral_pure_expr(&branch.cond, locals) {
                    return false;
                }
                locals.clone()
            };
            neutral_block(&branch.then_branch, &then_locals)
                && branch
                    .else_branch
                    .as_ref()
                    .is_none_or(|(_, otherwise)| neutral_expression(otherwise, locals))
        }
        syn::Expr::ForLoop(loop_expr) => {
            let Some(name) = ident_pattern(&loop_expr.pat) else {
                return false;
            };
            if !loop_expr.attrs.is_empty() || loop_expr.label.is_some() || !neutral_pure_expr(&loop_expr.expr, locals) {
                return false;
            }
            let mut body_locals = locals.clone();
            body_locals.insert(name);
            neutral_block(&loop_expr.body, &body_locals)
        }
        _ => false,
    }
}

fn neutral_block(block: &syn::Block, locals: &BTreeSet<String>) -> bool {
    block.stmts.iter().all(|statement| match statement {
        syn::Stmt::Macro(output) => output.attrs.is_empty() && neutral_output(&output.mac, locals),
        syn::Stmt::Expr(expression, _) => neutral_expression(expression, locals),
        _ => false,
    })
}

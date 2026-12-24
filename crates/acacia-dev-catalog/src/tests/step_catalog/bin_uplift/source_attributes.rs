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

/// A closed literal-only build script cannot add compiler cfg directives or
/// read Cargo's feature variables. Imports, helpers, expansions and every
/// unrecognized statement stay unknown.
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
        && neutral_block(&main.block)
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

/// `std::env::var("NAME").as_deref() == Ok("value")`, where the variable is not
/// one Cargo's features reach.
fn neutral_condition(expression: &syn::Expr) -> bool {
    let syn::Expr::Binary(compare) = expression else {
        return false;
    };
    let (syn::Expr::MethodCall(query), syn::Expr::Call(expected)) = (&*compare.left, &*compare.right) else {
        return false;
    };
    let syn::Expr::Call(environment) = &*query.receiver else {
        return false;
    };
    compare.attrs.is_empty()
        && matches!(compare.op, syn::BinOp::Eq(_))
        && query.attrs.is_empty()
        && query.method == "as_deref"
        && query.args.is_empty()
        && query.turbofish.is_none()
        && literal_argument(environment, &["std", "env", "var"])
            .is_some_and(|name| !name.starts_with("CARGO_FEATURE_") && name != "CARGO_CFG_FEATURE")
        && literal_argument(expected, &["Ok"]).is_some()
}

/// The literal a call of the function `expected` takes as its one argument.
fn literal_argument(call: &syn::ExprCall, expected: &[&str]) -> Option<String> {
    let syn::Expr::Path(function) = &*call.func else {
        return None;
    };
    let named = call.attrs.is_empty()
        && call.args.len() == 1
        && function.attrs.is_empty()
        && function.qself.is_none()
        && plain_path(&function.path, expected);
    named.then(|| safe_str_literal(&call.args[0])).flatten()
}

fn neutral_output(output: &syn::Macro) -> bool {
    if !plain_path(&output.path, &["println"]) && !plain_path(&output.path, &["std", "println"]) {
        return false;
    }
    let Some(value) = syn::parse2::<syn::Expr>(output.tokens.clone())
        .ok()
        .as_ref()
        .and_then(safe_str_literal)
    else {
        return false;
    };
    let directive = value.strip_prefix("cargo::").or_else(|| value.strip_prefix("cargo:"));
    !value.contains(['{', '}'])
        && directive.is_some_and(|directive| {
            ["rerun-if-env-changed=", "rustc-link-arg-bin="]
                .iter()
                .any(|prefix| directive.strip_prefix(prefix).is_some_and(|rest| !rest.is_empty()))
        })
}

fn neutral_expression(expression: &syn::Expr) -> bool {
    match expression {
        syn::Expr::Macro(output) => output.attrs.is_empty() && neutral_output(&output.mac),
        syn::Expr::Block(block) => block.attrs.is_empty() && block.label.is_none() && neutral_block(&block.block),
        syn::Expr::If(branch) => {
            branch.attrs.is_empty()
                && neutral_condition(&branch.cond)
                && neutral_block(&branch.then_branch)
                && branch
                    .else_branch
                    .as_ref()
                    .is_none_or(|(_, otherwise)| neutral_expression(otherwise))
        }
        _ => false,
    }
}

fn neutral_block(block: &syn::Block) -> bool {
    block.stmts.iter().all(|statement| match statement {
        syn::Stmt::Macro(output) => output.attrs.is_empty() && neutral_output(&output.mac),
        syn::Stmt::Expr(expression, _) => neutral_expression(expression),
        _ => false,
    })
}

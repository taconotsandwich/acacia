use syn::visit::{self, Visit};
use syn::{Expr, Pat, PathArguments, Stmt, Type};

#[derive(Clone, Debug)]
pub(in super::super) struct Directory {
    pub(in super::super) literal: String,
    pub(in super::super) root: Vec<String>,
    pub(in super::super) create: Vec<String>,
    pub(in super::super) builder: Vec<String>,
}

fn path(expression: &Expr) -> Option<Vec<String>> {
    let Expr::Path(value) = expression else {
        return None;
    };
    (value.qself.is_none()
        && value
            .path
            .segments
            .iter()
            .all(|part| matches!(part.arguments, PathArguments::None)))
    .then(|| super::segments(&value.path))
}

fn named(expression: &Expr, name: &str) -> bool {
    path(expression).is_some_and(|value| value == [name])
}

fn builder(expression: &Expr) -> Option<Vec<String>> {
    let expression = match expression {
        Expr::MethodCall(call)
            if call.method == "prefix"
                && call.args.len() == 1
                && matches!(
                    call.args.first(),
                    Some(Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Str(_),
                        ..
                    }))
                ) =>
        {
            &*call.receiver
        }
        other => other,
    };
    let Expr::Call(call) = expression else {
        return None;
    };
    if !call.args.is_empty() {
        return None;
    }
    let mut owner = path(&call.func)?;
    (owner.pop().as_deref() == Some("new")).then_some(owner)
}

struct Uses<'a> {
    name: &'a str,
    literal: &'a str,
    references: usize,
    bindings: usize,
    literals: usize,
    unsupported: bool,
    creates: Vec<Vec<String>>,
    builders: Vec<Vec<String>>,
}

impl<'ast> Visit<'ast> for Uses<'_> {
    fn visit_pat_ident(&mut self, pattern: &'ast syn::PatIdent) {
        self.bindings += usize::from(pattern.ident == self.name);
        visit::visit_pat_ident(self, pattern);
    }

    fn visit_expr_path(&mut self, expression: &'ast syn::ExprPath) {
        self.references +=
            usize::from(expression.qself.is_none() && expression.path.is_ident(self.name));
        visit::visit_expr_path(self, expression);
    }

    fn visit_lit_str(&mut self, literal: &'ast syn::LitStr) {
        self.literals += usize::from(literal.value() == self.literal);
    }

    fn visit_attribute(&mut self, _: &'ast syn::Attribute) {
        self.unsupported = true;
    }

    fn visit_macro(&mut self, _: &'ast syn::Macro) {
        self.unsupported = true;
    }

    fn visit_expr(&mut self, expression: &'ast Expr) {
        self.unsupported |= matches!(
            expression,
            Expr::Closure(_)
                | Expr::Async(_)
                | Expr::Unsafe(_)
                | Expr::If(_)
                | Expr::Match(_)
                | Expr::ForLoop(_)
                | Expr::Loop(_)
                | Expr::While(_)
                | Expr::Assign(_)
        );
        visit::visit_expr(self, expression);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if call.args.len() == 1 {
            if let Some(Expr::Reference(value)) = call.args.first() {
                if value.mutability.is_none() && named(&value.expr, self.name) {
                    if let Some(function) = path(&call.func) {
                        self.creates.push(function);
                    }
                }
            }
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "tempdir_in"
            && call.args.len() == 1
            && call
                .args
                .first()
                .is_some_and(|value| named(value, self.name))
        {
            if let Some(owner) = builder(&call.receiver) {
                self.builders.push(owner);
            }
        }
        visit::visit_expr_method_call(self, call);
    }
}

pub(super) fn candidates(signature: &syn::Signature, body: &syn::Block) -> Vec<Directory> {
    let strings = signature
        .inputs
        .iter()
        .filter_map(|input| {
            let syn::FnArg::Typed(input) = input else {
                return None;
            };
            let (Pat::Ident(binding), Type::Reference(reference)) = (&*input.pat, &*input.ty)
            else {
                return None;
            };
            let Type::Path(ty) = &*reference.elem else {
                return None;
            };
            (binding.mutability.is_none()
                && binding.by_ref.is_none()
                && binding.subpat.is_none()
                && reference.mutability.is_none()
                && ty.qself.is_none()
                && ty.path.is_ident("str"))
            .then(|| binding.ident.to_string())
        })
        .collect::<Vec<_>>();
    body.stmts
        .iter()
        .filter_map(|statement| {
            let Stmt::Local(local) = statement else {
                return None;
            };
            let Pat::Ident(binding) = &local.pat else {
                return None;
            };
            if binding.mutability.is_some() || binding.by_ref.is_some() || binding.subpat.is_some()
            {
                return None;
            }
            let init = local.init.as_ref()?;
            if init.diverge.is_some() {
                return None;
            }
            let Expr::MethodCall(child) = &*init.expr else {
                return None;
            };
            if child.method != "join" || child.args.len() != 1 {
                return None;
            }
            let child_value = child.args.first()?;
            if !matches!(
                child_value,
                Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(_),
                    ..
                })
            ) && !strings.iter().any(|name| named(child_value, name))
            {
                return None;
            }
            let Expr::MethodCall(prefix) = &*child.receiver else {
                return None;
            };
            if prefix.method != "join" || prefix.args.len() != 1 {
                return None;
            }
            let Some(Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(literal),
                ..
            })) = prefix.args.first()
            else {
                return None;
            };
            let Expr::Call(root) = &*prefix.receiver else {
                return None;
            };
            if !root.args.is_empty() {
                return None;
            }
            let root = path(&root.func)?;
            let name = binding.ident.to_string();
            let literal = literal.value();
            let mut uses = Uses {
                name: &name,
                literal: &literal,
                references: 0,
                bindings: 0,
                literals: 0,
                unsupported: false,
                creates: Vec::new(),
                builders: Vec::new(),
            };
            uses.visit_signature(signature);
            uses.visit_block(body);
            if uses.unsupported
                || uses.references != 2
                || uses.bindings != 1
                || uses.literals != 1
                || uses.creates.len() != 1
                || uses.builders.len() != 1
            {
                return None;
            }
            Some(Directory {
                literal: literal.clone(),
                root,
                create: uses.creates.pop()?,
                builder: uses.builders.pop()?,
            })
        })
        .collect()
}

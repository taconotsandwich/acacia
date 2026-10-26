use super::{Argument, Collector};
use syn::{Expr, GenericArgument, Pat, PathArguments};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Vector {
    Process(Vec<String>),
    Parameter(usize),
}

impl Collector {
    pub(in super::super) fn function(&mut self, signature: &syn::Signature, body: &syn::Block) {
        self.names.directories = super::directory_syntax::candidates(signature, body);
        self.names.local_bindings.extend(
            signature
                .generics
                .const_params()
                .map(|parameter| super::logical_name(&parameter.ident.to_string()).to_owned()),
        );
        for (at, input) in signature.inputs.iter().enumerate() {
            if let syn::FnArg::Typed(input) = input {
                self.names.take_bindings(super::Names::of(|bindings| {
                    syn::visit::Visit::visit_pat(bindings, &input.pat);
                }));
                if let Pat::Ident(binding) = &*input.pat {
                    if binding.by_ref.is_some() || binding.subpat.is_some() {
                        continue;
                    }
                    let name = binding.ident.to_string();
                    self.bindings.insert(name.clone());
                    self.vectors.insert(name, Vector::Parameter(at));
                }
            }
        }
        syn::visit::Visit::visit_block(self, body);
    }

    pub(super) fn vector(&self, expression: &Expr) -> Option<Vector> {
        match expression {
            Expr::Path(path) if path.path.segments.len() == 1 => self
                .vectors
                .get(&path.path.segments[0].ident.to_string())
                .cloned(),
            Expr::Paren(value) => self.vector(&value.expr),
            Expr::Group(value) => self.vector(&value.expr),
            Expr::MethodCall(collect) if collect.method == "collect" && collect.args.is_empty() => {
                let arguments = collect.turbofish.as_ref()?;
                let GenericArgument::Type(syn::Type::Path(ty)) = arguments.args.first()? else {
                    return None;
                };
                if arguments.args.len() != 1 || ty.qself.is_some() || ty.path.segments.len() != 1 {
                    return None;
                }
                let vec = &ty.path.segments[0];
                if vec.ident != "Vec" || !matches!(vec.arguments, PathArguments::AngleBracketed(_))
                {
                    return None;
                }
                let Expr::MethodCall(skip) = &*collect.receiver else {
                    return None;
                };
                (skip.method == "skip" && super::one(&skip.args))
                    .then(|| argv_path(&skip.receiver))
                    .flatten()
                    .map(Vector::Process)
            }
            _ => None,
        }
    }

    pub(super) fn first_argument(&self, expression: &Expr) -> Option<Argument> {
        match expression {
            Expr::Path(path) if path.path.segments.len() == 1 => self
                .arguments
                .get(&path.path.segments[0].ident.to_string())
                .cloned(),
            Expr::Paren(value) => self.first_argument(&value.expr),
            Expr::Group(value) => self.first_argument(&value.expr),
            Expr::Reference(value) if value.mutability.is_none() => {
                self.first_argument(&value.expr)
            }
            Expr::MethodCall(call) => {
                if call.method == "map" && call.args.len() == 1 {
                    if let Expr::Path(converter) = call.args.first()? {
                        if converter.qself.is_none()
                            && converter
                                .path
                                .segments
                                .iter()
                                .all(|part| matches!(part.arguments, PathArguments::None))
                        {
                            let mut owner = super::segments(&converter.path);
                            if owner.pop().as_deref() == Some("as_str") {
                                return Some(Argument::StringAsStr {
                                    value: Box::new(self.first_argument(&call.receiver)?),
                                    owner,
                                });
                            }
                        }
                    }
                    return None;
                }
                if call.method == "nth" && super::one(&call.args) {
                    return argv_path(&call.receiver).map(Argument::Process);
                }
                if call.method == "next" && call.args.is_empty() {
                    if let Expr::MethodCall(skip) = &*call.receiver {
                        if skip.method == "skip" && super::one(&skip.args) {
                            return argv_path(&skip.receiver).map(Argument::Process);
                        }
                    }
                }
                if call.method == "first" && call.args.is_empty() {
                    return self.vector(&call.receiver).map(|vector| match vector {
                        Vector::Process(path) => Argument::Process(path),
                        Vector::Parameter(at) => Argument::Parameter(at),
                    });
                }
                (call.args.is_empty()
                    && matches!(
                        call.method.to_string().as_str(),
                        "as_str"
                            | "as_deref"
                            | "unwrap"
                            | "unwrap_or_default"
                            | "clone"
                            | "cloned"
                            | "to_owned"
                            | "to_string"
                    ))
                .then(|| self.first_argument(&call.receiver))
                .flatten()
            }
            _ => None,
        }
    }
}

fn argv_path(expression: &Expr) -> Option<Vec<String>> {
    let Expr::Call(call) = expression else {
        return None;
    };
    let Expr::Path(function) = &*call.func else {
        return None;
    };
    let path = super::segments(&function.path);
    (call.args.is_empty() && path.last().is_some_and(|part| part == "args")).then_some(path)
}

pub(super) fn binding(pattern: &Pat) -> Option<&syn::PatIdent> {
    match pattern {
        Pat::Ident(binding) => Some(binding),
        Pat::TupleStruct(some) if some.path.is_ident("Some") && some.elems.len() == 1 => {
            match &some.elems[0] {
                Pat::Ident(binding) => Some(binding),
                _ => None,
            }
        }
        _ => None,
    }
}

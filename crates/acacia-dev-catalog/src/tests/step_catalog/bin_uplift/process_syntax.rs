use syn::buffer::{Cursor, TokenBuffer};
use syn::visit::{self, Visit};
use syn::{Expr, FnArg, Lit, Pat, PathArguments, Stmt, Type};

#[derive(Clone, Debug, Default)]
pub(in super::super) struct Uses {
    pub(in super::super) calls: Vec<(Vec<String>, usize)>,
    pub(in super::super) process_group: bool,
    pub(in super::super) creation_flags: bool,
    references: usize,
    handled: usize,
    unsupported: bool,
}

impl Uses {
    pub(in super::super) fn complete(&self) -> bool {
        !self.unsupported && self.references == self.handled
    }
}

#[derive(Clone, Debug)]
pub(in super::super) struct Inspection {
    pub(in super::super) program: String,
    pub(in super::super) owner: Vec<String>,
    pub(in super::super) words: Vec<String>,
    pub(in super::super) path_owners: Vec<Vec<String>>,
    pub(in super::super) uses: Uses,
}

#[derive(Clone, Debug, Default)]
pub(in super::super) struct Function {
    pub(in super::super) inspections: Vec<Inspection>,
    pub(in super::super) parameters: Vec<(usize, Vec<String>, Uses)>,
}

fn path(expression: &Expr) -> Option<Vec<String>> {
    let Expr::Path(value) = expression else {
        return None;
    };
    (value.attrs.is_empty()
        && value.qself.is_none()
        && value
            .path
            .segments
            .iter()
            .all(|part| matches!(part.arguments, PathArguments::None)))
    .then(|| super::segments(&value.path))
}

fn named(expression: &Expr, name: &str) -> bool {
    match expression {
        Expr::Reference(value) => named(&value.expr, name),
        Expr::Path(value) => value.qself.is_none() && value.path.is_ident(name),
        _ => false,
    }
}

fn binding(pattern: &Pat) -> Option<String> {
    let Pat::Ident(value) = pattern else {
        return None;
    };
    (value.attrs.is_empty()
        && value.by_ref.is_none()
        && value.subpat.is_none()
        && !value.ident.to_string().starts_with("r#"))
    .then(|| value.ident.to_string())
}

/// The innermost receiver first. This does not interpret aliases or macros.
fn chain(expression: &Expr) -> (&Expr, Vec<&syn::ExprMethodCall>) {
    let mut receiver = expression;
    let mut calls = Vec::new();
    while let Expr::MethodCall(call) = receiver {
        calls.push(call);
        receiver = &call.receiver;
    }
    calls.reverse();
    (receiver, calls)
}

struct Audit<'a> {
    name: &'a str,
    uses: Uses,
    discarded: bool,
}

impl<'ast> Visit<'ast> for Audit<'_> {
    fn visit_stmt(&mut self, statement: &'ast Stmt) {
        if let Stmt::Local(local) = statement
            && matches!(local.pat, Pat::Wild(_))
            && let Some(init) = &local.init
            && named(&init.expr, self.name)
        {
            self.uses.handled += 1;
        }
        let saved = self.discarded;
        self.discarded = matches!(statement, Stmt::Expr(Expr::MethodCall(_), Some(_)));
        visit::visit_stmt(self, statement);
        self.discarded = saved;
    }

    fn visit_expr(&mut self, expression: &'ast Expr) {
        self.uses.unsupported |= matches!(expression, Expr::Verbatim(_) | Expr::Unsafe(_));
        visit::visit_expr(self, expression);
    }

    fn visit_pat_ident(&mut self, value: &'ast syn::PatIdent) {
        self.uses.unsupported |= value.ident == self.name;
        visit::visit_pat_ident(self, value);
    }

    fn visit_expr_path(&mut self, value: &'ast syn::ExprPath) {
        self.uses.references += usize::from(value.qself.is_none() && value.path.is_ident(self.name));
        visit::visit_expr_path(self, value);
    }

    fn visit_attribute(&mut self, attribute: &'ast syn::Attribute) {
        // cfg only removes syntax; every retained branch is still audited.
        self.uses.unsupported |= !attribute.path().is_ident("cfg");
    }

    fn visit_item(&mut self, _: &'ast syn::Item) {
        self.uses.unsupported = true;
    }

    fn visit_macro(&mut self, value: &'ast syn::Macro) {
        fn mentions(mut cursor: Cursor<'_>, name: &str) -> bool {
            while !cursor.eof() {
                if let Some((ident, next)) = cursor.ident() {
                    if ident == name {
                        return true;
                    }
                    cursor = next;
                } else if let Some((punctuation, next)) = cursor.punct() {
                    // A nested invocation can introduce references absent from
                    // these tokens. Logical `!` is conservatively unsupported too.
                    if punctuation.as_char() == '!' {
                        return true;
                    }
                    cursor = next;
                } else if let Some((inside, _, _, next)) = cursor.any_group() {
                    if mentions(inside, name) {
                        return true;
                    }
                    cursor = next;
                } else {
                    match cursor.token_tree() {
                        Some((_, next)) => {
                            cursor = next;
                        }
                        _ => {
                            break;
                        }
                    }
                }
            }
            false
        }
        self.uses.unsupported |= mentions(TokenBuffer::new2(value.tokens.clone()).begin(), self.name);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        for (at, argument) in call.args.iter().enumerate() {
            if named(argument, self.name)
                && let Some(function) = path(&call.func)
            {
                self.uses.calls.push((function, at));
                self.uses.handled += 1;
            }
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, outer: &'ast syn::ExprMethodCall) {
        let discarded = std::mem::take(&mut self.discarded);
        let expression = Expr::MethodCall(outer.clone());
        let (receiver, calls) = chain(&expression);
        if !named(receiver, self.name) {
            visit::visit_expr_method_call(self, outer);
            self.discarded = discarded;
            return;
        }
        let mut terminal = false;
        let mut supported = true;
        for call in &calls {
            if !terminal {
                supported &= call.attrs.is_empty()
                    && call.turbofish.is_none()
                    && match call.method.to_string().as_str() {
                        "stdin" | "stdout" | "stderr" => call.args.len() == 1,
                        "process_group" => {
                            self.uses.process_group = true;
                            call.args.len() == 1
                        }
                        "creation_flags" => {
                            self.uses.creation_flags = true;
                            call.args.len() == 1
                        }
                        "spawn" | "status" | "output" => {
                            terminal = true;
                            call.args.is_empty()
                        }
                        _ => false,
                    };
            }
        }
        // I/O setters return &mut Command. As a value that could escape
        // into an alias; only a discarded result preserves this proof.
        self.uses.handled += usize::from(supported && (terminal || discarded));
        // The owned clone only inspects the chain. Visit original syntax so
        // captured/reborrowed command uses in arguments remain unaccounted.
        fn arguments(audit: &mut Audit<'_>, expression: &Expr) {
            if let Expr::MethodCall(call) = expression {
                arguments(audit, &call.receiver);
                for argument in &call.args {
                    audit.visit_expr(argument);
                }
            } else {
                audit.visit_expr(expression);
            }
        }
        arguments(self, &outer.receiver);
        for argument in &outer.args {
            self.visit_expr(argument);
        }
        self.discarded = discarded;
    }
}

fn audit<'a>(name: &str, statements: impl Iterator<Item = &'a Stmt>) -> Uses {
    let mut audit = Audit {
        name,
        uses: Uses::default(),
        discarded: false,
    };
    for statement in statements {
        audit.visit_stmt(statement);
    }
    audit.uses
}

fn literal(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Lit(syn::ExprLit {
            attrs,
            lit: Lit::Str(value),
            ..
        }) if attrs.is_empty() => Some(value.value()),
        _ => None,
    }
}

/// A dynamic justfile path is supported only through the actual immutable
/// standard Path parameter + inherent join shape, not an arbitrary callback.
fn justfile_path(expression: &Expr, signature: &syn::Signature, body: &syn::Block) -> Option<Vec<String>> {
    let Expr::MethodCall(join) = expression else {
        return None;
    };
    if !join.attrs.is_empty()
        || join.method != "join"
        || join.turbofish.is_some()
        || join.args.len() != 1
        || literal(join.args.first()?).is_none()
    {
        return None;
    }
    let root = path(&join.receiver)?;
    let [name] = root.as_slice() else { return None };
    let name = name.as_str();
    struct Shadows<'a> {
        name: &'a str,
        found: bool,
    }
    impl<'ast> Visit<'ast> for Shadows<'_> {
        fn visit_pat_ident(&mut self, pattern: &'ast syn::PatIdent) {
            self.found |= pattern.ident == self.name;
            visit::visit_pat_ident(self, pattern);
        }
    }
    let mut shadows = Shadows { name, found: false };
    shadows.visit_block(body);
    if shadows.found {
        return None;
    }
    signature.inputs.iter().find_map(|input| {
        let FnArg::Typed(input) = input else {
            return None;
        };
        let Pat::Ident(parameter) = &*input.pat else {
            return None;
        };
        if !parameter.attrs.is_empty()
            || parameter.ident != name
            || parameter.mutability.is_some()
            || parameter.by_ref.is_some()
            || parameter.subpat.is_some()
        {
            return None;
        }
        let Type::Reference(reference) = &*input.ty else {
            return None;
        };
        let Type::Path(owner) = &*reference.elem else {
            return None;
        };
        (reference.mutability.is_none()
            && owner.qself.is_none()
            && owner
                .path
                .segments
                .iter()
                .all(|part| matches!(part.arguments, PathArguments::None)))
        .then(|| super::segments(&owner.path))
    })
}

fn arguments(
    calls: &[&syn::ExprMethodCall],
    signature: &syn::Signature,
    body: &syn::Block,
) -> Option<(Vec<String>, Vec<Vec<String>>)> {
    let mut words = Vec::new();
    let mut path_owners = Vec::new();
    for call in calls {
        if !call.attrs.is_empty() || call.turbofish.is_some() {
            return None;
        }
        match call.method.to_string().as_str() {
            "arg" if call.args.len() == 1 => {
                let expression = call.args.first()?;
                let value = if let Some(value) = literal(expression) {
                    value
                } else {
                    if !matches!(words.last().map(String::as_str), Some("--justfile" | "-f")) {
                        return None;
                    }
                    path_owners.push(justfile_path(expression, signature, body)?);
                    "<justfile>".to_owned()
                };
                words.push(value);
            }
            "args" if call.args.len() == 1 => {
                let Expr::Array(array) = call.args.first()? else {
                    return None;
                };
                if !array.attrs.is_empty() {
                    return None;
                }
                words.extend(array.elems.iter().map(literal).collect::<Option<Vec<_>>>()?);
            }
            _ => return None,
        }
    }
    Some((words, path_owners))
}

pub(in super::super) fn function(signature: &syn::Signature, body: &syn::Block) -> Function {
    if signature.receiver().is_some()
        || matches!(signature.safety, syn::Safety::Unsafe(_))
        || !signature.generics.params.is_empty()
        || signature.inputs.iter().any(|input| match input {
            FnArg::Typed(input) => !input.attrs.is_empty(),
            FnArg::Receiver(_) => true,
        })
    {
        return Function::default();
    }
    let mut found = Function::default();
    for (at, input) in signature.inputs.iter().enumerate() {
        let FnArg::Typed(input) = input else { continue };
        let (Some(name), Type::Reference(reference)) = (binding(&input.pat), &*input.ty) else {
            continue;
        };
        let Type::Path(owner) = &*reference.elem else {
            continue;
        };
        if reference.mutability.is_none() || owner.qself.is_some() {
            continue;
        }
        found
            .parameters
            .push((at, super::segments(&owner.path), audit(&name, body.stmts.iter())));
    }
    for (at, statement) in body.stmts.iter().enumerate() {
        let Stmt::Local(local) = statement else {
            continue;
        };
        let Some(name) = binding(&local.pat) else {
            continue;
        };
        let Some(init) = &local.init else { continue };
        if !local.attrs.is_empty() || init.diverge.is_some() {
            continue;
        }
        let Expr::Call(create) = &*init.expr else {
            continue;
        };
        if !create.attrs.is_empty() {
            continue;
        }
        let Some(mut owner) = path(&create.func) else {
            continue;
        };
        let Some(program) = create.args.first().and_then(literal) else {
            continue;
        };
        if owner.pop().as_deref() != Some("new")
            || create.args.len() != 1
            || !matches!(program.as_str(), "just" | "/bin/ps")
        {
            continue;
        }
        let mut calls = Vec::new();
        let mut end = at + 1;
        while let Some(Stmt::Expr(expression, Some(_))) = body.stmts.get(end) {
            let (receiver, chain) = chain(expression);
            if !named(receiver, &name)
                || chain.is_empty()
                || !chain
                    .iter()
                    .all(|call| matches!(call.method.to_string().as_str(), "arg" | "args"))
            {
                break;
            }
            calls.extend(chain);
            end += 1;
        }
        let Some((words, path_owners)) = arguments(&calls, signature, body) else {
            continue;
        };
        let mut argument_uses = Audit {
            name: &name,
            uses: Uses::default(),
            discarded: false,
        };
        for call in &calls {
            for argument in &call.args {
                argument_uses.visit_expr(argument);
            }
        }
        if argument_uses.uses.references != 0 || argument_uses.uses.unsupported {
            continue;
        }
        let uses = audit(&name, body.stmts[..at].iter().chain(body.stmts[end..].iter()));
        found.inspections.push(Inspection {
            program,
            owner,
            words,
            path_owners,
            uses,
        });
    }
    found
}

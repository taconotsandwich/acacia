//! Prints an item's declaration from rustdoc's typed JSON. It does not slice the
//! source: a derived item's span points at the derive, and a macro-made item has
//! no source to slice. Paths print as their last segment, since a derive's are
//! spelled like `$crate::fmt::Formatter`.

use super::model::{
    Abi, Binding, BoundModifier, Constant, Constraint, Crate, DynTrait, Enum, Function,
    FunctionHeader, FunctionPointer, FunctionSignature, GenericArg, GenericArgs, GenericBound,
    GenericParam, GenericParamKind, Generics, Impl, Inner, Item, MacroKind, Path, ProcMacro,
    Static, Struct, StructKind, Term, Trait, Type, TypeAlias, Union, Variant, VariantKind,
    Visibility, WherePredicate,
};

/// A function whose parameters would run past this goes one parameter a line.
const WRAP_WIDTH: usize = 80;

/// What a page shows as an item's declaration. Kinds with no declaration of
/// their own, such as modules, give nothing.
pub(super) fn item_signature(krate: &Crate, item: &Item) -> String {
    let name = item.name.as_deref().unwrap_or_default();
    let vis = visibility(item);
    match &item.inner {
        Inner::Struct(body) => struct_signature(krate, vis, name, body),
        Inner::Union(body) => union_signature(vis, name, body),
        Inner::Enum(body) => enum_signature(vis, name, body),
        Inner::Trait(body) => trait_signature(vis, name, body),
        Inner::Function(body) => function_signature(vis, name, body),
        Inner::TypeAlias(body) => alias_signature(vis, name, body),
        Inner::Constant { r#type, r#const } => {
            let value = shown_value(r#const);
            format!("{vis}const {name}: {}{value};", type_text(r#type))
        }
        Inner::Static(body) => static_signature(vis, name, body),
        Inner::Macro(text) => text.clone(),
        Inner::ProcMacro(body) => proc_macro_signature(name, body),
        Inner::StructField(ty) => format!("{vis}{name}: {}", type_text(ty)),
        Inner::Variant(body) => variant_signature(krate, name, body),
        Inner::AssocConst { r#type, value } => {
            let value = value
                .as_ref()
                .map_or_else(String::new, |value| format!(" = {value}"));
            format!("{vis}const {name}: {}{value};", type_text(r#type))
        }
        Inner::AssocType {
            generics,
            bounds,
            r#type,
        } => assoc_type_signature(name, generics, bounds, r#type.as_ref()),
        Inner::Module(_)
        | Inner::ExternCrate(_)
        | Inner::Use(_)
        | Inner::TraitAlias(_)
        | Inner::Impl(_)
        | Inner::ExternType
        | Inner::Primitive(_) => String::new(),
    }
}

/// `impl<T: Copy> Owner<T>`, for a member whose bounds would otherwise be lost. An
/// impl that only repeats its type, such as `impl<'a> Owner<'a>`, gives no header.
pub(super) fn impl_header(body: &Impl) -> Option<String> {
    (!repeats_its_type(body)).then(|| {
        format!(
            "impl{} {}{}",
            generic_params(&body.generics.params),
            type_text(&body.r#for),
            where_clause(&body.generics.where_predicates),
        )
    })
}

fn repeats_its_type(body: &Impl) -> bool {
    let generics = &body.generics;
    let unbounded = generics.where_predicates.is_empty()
        && generics.params.iter().all(|param| match &param.kind {
            GenericParamKind::Lifetime { outlives } => outlives.is_empty(),
            GenericParamKind::Type { bounds, .. } => bounds.is_empty(),
            GenericParamKind::Const { .. } => true,
        });
    let Type::ResolvedPath(path) = &body.r#for else {
        return false;
    };
    let args = match &path.args {
        Some(GenericArgs::AngleBracketed { args, constraints }) if constraints.is_empty() => {
            args.as_slice()
        }
        None => &[],
        Some(_) => return false,
    };
    let mut names = generics.params.iter().map(|param| param.name.as_str());
    unbounded
        && args.iter().all(|arg| {
            let arg = generic_arg(arg);
            arg == "'_" || names.next() == Some(arg.as_str())
        })
        && names.next().is_none()
}

const fn visibility(item: &Item) -> &'static str {
    match item.visibility {
        Visibility::Public => "pub ",
        Visibility::Default | Visibility::Crate | Visibility::Restricted(_) => "",
    }
}

/// A plain struct's fields are listed as members, so only a tuple's show here.
fn struct_signature(krate: &Crate, vis: &str, name: &str, body: &Struct) -> String {
    let generics = &body.generics;
    let params = generic_params(&generics.params);
    let clause = where_clause(&generics.where_predicates);
    match &body.kind {
        StructKind::Unit => format!("{vis}struct {name}{params}{clause};"),
        StructKind::Plain { .. } => format!("{vis}struct {name}{params}{clause}"),
        StructKind::Tuple(fields) => {
            let fields = tuple_fields(krate, fields, true);
            format!("{vis}struct {name}{params}({fields}){clause};")
        }
    }
}

/// A stripped field shows as `_`, as rustdoc's own pages do.
fn tuple_fields(krate: &Crate, fields: &[Option<u32>], with_visibility: bool) -> String {
    let field = |id: &Option<u32>| {
        let Some(item) = id.and_then(|id| krate.index.get(&id)) else {
            return "_".to_string();
        };
        let Inner::StructField(ty) = &item.inner else {
            return "_".to_string();
        };
        let vis = if with_visibility {
            visibility(item)
        } else {
            ""
        };
        format!("{vis}{}", type_text(ty))
    };
    fields.iter().map(field).collect::<Vec<_>>().join(", ")
}

fn union_signature(vis: &str, name: &str, body: &Union) -> String {
    format!(
        "{vis}union {name}{}{}",
        generic_params(&body.generics.params),
        where_clause(&body.generics.where_predicates),
    )
}

fn enum_signature(vis: &str, name: &str, body: &Enum) -> String {
    format!(
        "{vis}enum {name}{}{}",
        generic_params(&body.generics.params),
        where_clause(&body.generics.where_predicates),
    )
}

fn trait_signature(vis: &str, name: &str, body: &Trait) -> String {
    let safety = if body.is_unsafe { "unsafe " } else { "" };
    let auto = if body.is_auto { "auto " } else { "" };
    let bounds = if body.bounds.is_empty() {
        String::new()
    } else {
        format!(": {}", bounds_text(&body.bounds))
    };
    format!(
        "{vis}{safety}{auto}trait {name}{}{bounds}{}",
        generic_params(&body.generics.params),
        where_clause(&body.generics.where_predicates),
    )
}

fn function_signature(vis: &str, name: &str, body: &Function) -> String {
    let start = format!(
        "{vis}{}fn {name}{}",
        header_text(&body.header),
        generic_params(&body.generics.params),
    );
    format!(
        "{start}{}{}",
        parameters_and_output(&start, &body.sig),
        where_clause(&body.generics.where_predicates),
    )
}

fn parameters_and_output(start: &str, sig: &FunctionSignature) -> String {
    let mut inputs: Vec<String> = sig
        .inputs
        .iter()
        .map(|(name, ty)| input_text(name, ty))
        .collect();
    if sig.is_c_variadic {
        inputs.push("...".to_string());
    }
    let output = sig
        .output
        .as_ref()
        .map_or_else(String::new, |ty| format!(" -> {}", type_text(ty)));
    let single = format!("({}){output}", inputs.join(", "));
    if start.len() + single.len() <= WRAP_WIDTH || inputs.is_empty() {
        return single;
    }
    let lines: Vec<String> = inputs.iter().map(|text| format!("    {text},\n")).collect();
    format!("(\n{}){output}", lines.concat())
}

fn input_text(name: &str, ty: &Type) -> String {
    if name != "self" {
        return format!("{name}: {}", type_text(ty));
    }
    match ty {
        Type::Generic(generic) if generic == "Self" => "self".to_string(),
        Type::BorrowedRef {
            lifetime,
            is_mutable,
            r#type,
        } if matches!(r#type.as_ref(), Type::Generic(generic) if generic == "Self") => {
            format!("{}self", reference_prefix(lifetime.as_deref(), *is_mutable))
        }
        _ => format!("self: {}", type_text(ty)),
    }
}

fn header_text(header: &FunctionHeader) -> String {
    let mut text = String::new();
    if header.is_const {
        text.push_str("const ");
    }
    if header.is_async {
        text.push_str("async ");
    }
    if header.is_unsafe {
        text.push_str("unsafe ");
    }
    match &header.abi {
        Abi::Rust => {}
        Abi::C(_) => text.push_str("extern \"C\" "),
        Abi::System(_) => text.push_str("extern \"system\" "),
        Abi::Other(abi) => text.push_str(&format!("extern \"{abi}\" ")),
    }
    text
}

fn alias_signature(vis: &str, name: &str, body: &TypeAlias) -> String {
    format!(
        "{vis}type {name}{} = {}{};",
        generic_params(&body.generics.params),
        type_text(&body.r#type),
        where_clause(&body.generics.where_predicates),
    )
}

/// rustdoc writes `_` for an initializer that is not a literal, and sometimes
/// knows the value it comes to.
fn shown_value(constant: &Constant) -> String {
    match (constant.expr.as_str(), &constant.value) {
        ("_", None) => String::new(),
        ("_", Some(value)) => format!(" = {value}"),
        (expr, _) => format!(" = {expr}"),
    }
}

fn static_signature(vis: &str, name: &str, body: &Static) -> String {
    let safety = if body.is_unsafe { "unsafe " } else { "" };
    let mutable = if body.is_mutable { "mut " } else { "" };
    let value = if body.expr == "_" {
        String::new()
    } else {
        format!(" = {}", body.expr)
    };
    format!(
        "{vis}{safety}static {mutable}{name}: {}{value};",
        type_text(&body.r#type)
    )
}

fn proc_macro_signature(name: &str, body: &ProcMacro) -> String {
    match body.kind {
        MacroKind::Bang => format!("{name}!()"),
        MacroKind::Attr => format!("#[{name}]"),
        MacroKind::Derive => format!("#[derive({name})]"),
    }
}

fn variant_signature(krate: &Crate, name: &str, body: &Variant) -> String {
    let fields = match &body.kind {
        VariantKind::Plain => String::new(),
        VariantKind::Tuple(fields) => format!("({})", tuple_fields(krate, fields, false)),
        VariantKind::Struct { fields } => {
            let fields: Vec<String> = fields
                .iter()
                .filter_map(|id| krate.index.get(id))
                .map(|field| item_signature(krate, field))
                .collect();
            format!(" {{ {} }}", fields.join(", "))
        }
    };
    let discriminant = body
        .discriminant
        .as_ref()
        .map_or_else(String::new, |value| format!(" = {}", value.expr));
    format!("{name}{fields}{discriminant}")
}

fn assoc_type_signature(
    name: &str,
    generics: &Generics,
    bounds: &[GenericBound],
    ty: Option<&Type>,
) -> String {
    let bounds = if bounds.is_empty() {
        String::new()
    } else {
        format!(": {}", bounds_text(bounds))
    };
    let value = ty.map_or_else(String::new, |ty| format!(" = {}", type_text(ty)));
    format!(
        "type {name}{}{bounds}{value}{};",
        generic_params(&generics.params),
        where_clause(&generics.where_predicates),
    )
}

/// `<'a, T: Bound = Default, const N: usize>`, or nothing when there are none. A
/// synthetic parameter shows as `impl Trait` in its argument instead.
fn generic_params(params: &[GenericParam]) -> String {
    let shown: Vec<String> = params
        .iter()
        .filter(|param| {
            !matches!(
                param.kind,
                GenericParamKind::Type {
                    is_synthetic: true,
                    ..
                }
            )
        })
        .map(generic_param)
        .collect();
    if shown.is_empty() {
        String::new()
    } else {
        format!("<{}>", shown.join(", "))
    }
}

fn generic_param(param: &GenericParam) -> String {
    let name = &param.name;
    match &param.kind {
        GenericParamKind::Lifetime { outlives } if outlives.is_empty() => name.clone(),
        GenericParamKind::Lifetime { outlives } => format!("{name}: {}", outlives.join(" + ")),
        GenericParamKind::Type {
            bounds, default, ..
        } => {
            let bounds = if bounds.is_empty() {
                String::new()
            } else {
                format!(": {}", bounds_text(bounds))
            };
            let default = default
                .as_ref()
                .map_or_else(String::new, |ty| format!(" = {}", type_text(ty)));
            format!("{name}{bounds}{default}")
        }
        GenericParamKind::Const { r#type, default } => {
            let default = default
                .as_ref()
                .map_or_else(String::new, |value| format!(" = {value}"));
            format!("const {name}: {}{default}", type_text(r#type))
        }
    }
}

fn where_clause(predicates: &[WherePredicate]) -> String {
    if predicates.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = predicates
        .iter()
        .map(|predicate| format!("    {},", predicate_text(predicate)))
        .collect();
    format!("\nwhere\n{}", lines.join("\n"))
}

fn predicate_text(predicate: &WherePredicate) -> String {
    match predicate {
        WherePredicate::Bound {
            r#type,
            bounds,
            generic_params,
        } => format!(
            "{}{}: {}",
            higher_ranked(generic_params),
            type_text(r#type),
            bounds_text(bounds)
        ),
        WherePredicate::Lifetime { lifetime, outlives } => {
            format!("{lifetime}: {}", outlives.join(" + "))
        }
        WherePredicate::Eq { lhs, rhs } => {
            format!("{} = {}", type_text(lhs), term_text(rhs))
        }
    }
}

/// `for<'a> `, or nothing.
fn higher_ranked(params: &[GenericParam]) -> String {
    if params.is_empty() {
        return String::new();
    }
    format!("for{} ", generic_params(params))
}

fn bounds_text(bounds: &[GenericBound]) -> String {
    bounds
        .iter()
        .map(bound_text)
        .collect::<Vec<_>>()
        .join(" + ")
}

fn bound_text(bound: &GenericBound) -> String {
    match bound {
        GenericBound::TraitBound {
            r#trait,
            generic_params,
            modifier,
        } => {
            let modifier = match modifier {
                BoundModifier::None => "",
                BoundModifier::Maybe => "?",
                BoundModifier::MaybeConst => "[const] ",
            };
            format!(
                "{modifier}{}{}",
                higher_ranked(generic_params),
                path_text(r#trait)
            )
        }
        GenericBound::Outlives(lifetime) => lifetime.clone(),
        GenericBound::Use(_) => "use<..>".to_string(),
    }
}

pub(super) fn path_text(path: &Path) -> String {
    let name = path.path.rsplit("::").next().unwrap_or(&path.path);
    let args = path.args.as_ref().map_or_else(String::new, args_text);
    format!("{name}{args}")
}

fn args_text(args: &GenericArgs) -> String {
    match args {
        GenericArgs::AngleBracketed { args, constraints } => {
            let shown: Vec<String> = args
                .iter()
                .map(generic_arg)
                .chain(constraints.iter().map(constraint_text))
                .collect();
            if shown.is_empty() {
                String::new()
            } else {
                format!("<{}>", shown.join(", "))
            }
        }
        GenericArgs::Parenthesized { inputs, output } => {
            let output = output
                .as_ref()
                .map_or_else(String::new, |ty| format!(" -> {}", type_text(ty)));
            format!("({}){output}", types_text(inputs))
        }
        GenericArgs::ReturnTypeNotation => "(..)".to_string(),
    }
}

fn generic_arg(arg: &GenericArg) -> String {
    match arg {
        GenericArg::Lifetime(lifetime) => lifetime.clone(),
        GenericArg::Type(ty) => type_text(ty),
        GenericArg::Const(constant) => constant_text(constant),
        GenericArg::Infer => "_".to_string(),
    }
}

fn constant_text(constant: &Constant) -> String {
    match (constant.expr.as_str(), &constant.value) {
        ("_", Some(value)) => value.clone(),
        (expr, _) => expr.to_string(),
    }
}

fn constraint_text(constraint: &Constraint) -> String {
    let args = constraint.args.as_ref().map_or_else(String::new, args_text);
    match &constraint.binding {
        Binding::Equality(term) => format!("{}{args} = {}", constraint.name, term_text(term)),
        Binding::Constraint(bounds) => {
            format!("{}{args}: {}", constraint.name, bounds_text(bounds))
        }
    }
}

fn term_text(term: &Term) -> String {
    match term {
        Term::Type(ty) => type_text(ty),
        Term::Constant(constant) => constant_text(constant),
    }
}

pub(super) fn type_text(ty: &Type) -> String {
    match ty {
        Type::ResolvedPath(path) => path_text(path),
        Type::DynTrait(body) => dyn_text(body),
        Type::Generic(name) | Type::Primitive(name) => name.clone(),
        Type::FunctionPointer(pointer) => pointer_text(pointer),
        Type::Tuple(types) => match types.as_slice() {
            [one] => format!("({},)", type_text(one)),
            _ => format!("({})", types_text(types)),
        },
        Type::Slice(element) => format!("[{}]", type_text(element)),
        Type::Array { r#type, len } => format!("[{}; {len}]", type_text(r#type)),
        Type::Pat { r#type } => type_text(r#type),
        Type::ImplTrait(bounds) => format!("impl {}", bounds_text(bounds)),
        Type::Infer => "_".to_string(),
        Type::RawPointer { is_mutable, r#type } => {
            let kind = if *is_mutable { "mut" } else { "const" };
            format!("*{kind} {}", pointee_text(r#type))
        }
        Type::BorrowedRef {
            lifetime,
            is_mutable,
            r#type,
        } => format!(
            "{}{}",
            reference_prefix(lifetime.as_deref(), *is_mutable),
            pointee_text(r#type)
        ),
        Type::QualifiedPath {
            name,
            args,
            self_type,
            r#trait,
        } => qualified_text(name, args.as_deref(), self_type, r#trait.as_ref()),
    }
}

fn types_text(types: &[Type]) -> String {
    types.iter().map(type_text).collect::<Vec<_>>().join(", ")
}

fn reference_prefix(lifetime: Option<&str>, is_mutable: bool) -> String {
    let lifetime = lifetime.map_or_else(String::new, |lifetime| format!("{lifetime} "));
    let mutable = if is_mutable { "mut " } else { "" };
    format!("&{lifetime}{mutable}")
}

/// `&dyn A + B` does not parse: the `+` needs parentheses behind a pointer.
fn pointee_text(ty: &Type) -> String {
    let text = type_text(ty);
    let many_bounds = match ty {
        Type::DynTrait(body) => body.traits.len() + usize::from(body.lifetime.is_some()) > 1,
        Type::ImplTrait(bounds) => bounds.len() > 1,
        _ => false,
    };
    if many_bounds {
        format!("({text})")
    } else {
        text
    }
}

fn dyn_text(body: &DynTrait) -> String {
    let traits = body.traits.iter().map(|poly| {
        format!(
            "{}{}",
            higher_ranked(&poly.generic_params),
            path_text(&poly.r#trait)
        )
    });
    let all: Vec<String> = traits.chain(body.lifetime.clone()).collect();
    format!("dyn {}", all.join(" + "))
}

fn pointer_text(pointer: &FunctionPointer) -> String {
    let inputs: Vec<String> = pointer
        .sig
        .inputs
        .iter()
        .map(|(name, ty)| {
            if name.is_empty() || name == "_" {
                type_text(ty)
            } else {
                input_text(name, ty)
            }
        })
        .collect();
    let output = pointer
        .sig
        .output
        .as_ref()
        .map_or_else(String::new, |ty| format!(" -> {}", type_text(ty)));
    format!(
        "{}{}fn({}){output}",
        higher_ranked(&pointer.generic_params),
        header_text(&pointer.header),
        inputs.join(", "),
    )
}

/// `T::Item` when there is no trait to name, and `<T as Trait>::Item` when there is.
fn qualified_text(
    name: &str,
    args: Option<&GenericArgs>,
    self_type: &Type,
    r#trait: Option<&Path>,
) -> String {
    let args = args.map_or_else(String::new, args_text);
    let owner = type_text(self_type);
    match r#trait.filter(|path| !path.path.is_empty()) {
        Some(path) => format!("<{owner} as {}>::{name}{args}", path_text(path)),
        None => format!("{owner}::{name}{args}"),
    }
}

#[cfg(test)]
#[path = "../../tests/docs/rust/signature/mod.rs"]
mod tests;

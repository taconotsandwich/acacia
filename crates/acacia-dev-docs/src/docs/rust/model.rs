//! The parts of rustdoc's JSON the site reads. Every kind of item and type is
//! spelled out, so a shape rustdoc changes without bumping its format version
//! fails the parse rather than dropping members from pages.

use std::collections::HashMap;

use serde::{Deserialize, de::IgnoredAny};

#[derive(Debug, Deserialize)]
pub(super) struct Crate {
    pub(super) root: u32,
    pub(super) index: HashMap<u32, Item>,
    pub(super) paths: HashMap<u32, ItemSummary>,
}

/// Where an item is defined. Names it across crates, whose ids differ.
#[derive(Debug, Deserialize)]
pub(super) struct ItemSummary {
    pub(super) path: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Item {
    pub(super) name: Option<String>,
    pub(super) crate_id: u32,
    pub(super) span: Option<Span>,
    pub(super) visibility: Visibility,
    pub(super) docs: Option<String>,
    /// What each intra-doc link in `docs` points at, by the link's text.
    pub(super) links: HashMap<String, u32>,
    pub(super) inner: Inner,
}

#[derive(Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Span {
    pub(super) filename: String,
    pub(super) begin: (u32, u32),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Visibility {
    Public,
    Default,
    Crate,
    Restricted(IgnoredAny),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Inner {
    Module(Module),
    ExternCrate(IgnoredAny),
    Use(Use),
    Union(Union),
    Struct(Struct),
    StructField(Type),
    Enum(Enum),
    Variant(Variant),
    Function(Function),
    Trait(Trait),
    TraitAlias(IgnoredAny),
    Impl(Box<Impl>),
    TypeAlias(TypeAlias),
    Constant {
        r#type: Type,
        r#const: Constant,
    },
    Static(Static),
    ExternType,
    Macro(String),
    ProcMacro(ProcMacro),
    Primitive(IgnoredAny),
    AssocConst {
        r#type: Type,
        value: Option<String>,
    },
    AssocType {
        generics: Generics,
        bounds: Vec<GenericBound>,
        r#type: Option<Type>,
    },
}

#[derive(Debug, Deserialize)]
pub(super) struct Module {
    pub(super) items: Vec<u32>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Use {
    pub(super) id: Option<u32>,
    pub(super) name: String,
    pub(super) is_glob: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct Union {
    pub(super) generics: Generics,
    pub(super) fields: Vec<u32>,
    pub(super) impls: Vec<u32>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Struct {
    pub(super) kind: StructKind,
    pub(super) generics: Generics,
    pub(super) impls: Vec<u32>,
}

/// A tuple's `None` is a field rustdoc stripped as private.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum StructKind {
    Unit,
    Tuple(Vec<Option<u32>>),
    Plain { fields: Vec<u32> },
}

#[derive(Debug, Deserialize)]
pub(super) struct Enum {
    pub(super) generics: Generics,
    pub(super) variants: Vec<u32>,
    pub(super) impls: Vec<u32>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Variant {
    pub(super) kind: VariantKind,
    pub(super) discriminant: Option<Discriminant>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum VariantKind {
    Plain,
    Tuple(Vec<Option<u32>>),
    Struct { fields: Vec<u32> },
}

#[derive(Debug, Deserialize)]
pub(super) struct Discriminant {
    pub(super) expr: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct Function {
    pub(super) sig: FunctionSignature,
    pub(super) generics: Generics,
    pub(super) header: FunctionHeader,
    pub(super) has_body: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct FunctionSignature {
    pub(super) inputs: Vec<(String, Type)>,
    pub(super) output: Option<Type>,
    pub(super) is_c_variadic: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct FunctionHeader {
    pub(super) is_const: bool,
    pub(super) is_unsafe: bool,
    pub(super) is_async: bool,
    pub(super) abi: Abi,
}

#[derive(Debug, Deserialize)]
pub(super) enum Abi {
    Rust,
    C(IgnoredAny),
    System(IgnoredAny),
    Other(String),
}

#[derive(Debug, Deserialize)]
pub(super) struct Trait {
    pub(super) is_auto: bool,
    pub(super) is_unsafe: bool,
    pub(super) items: Vec<u32>,
    pub(super) generics: Generics,
    pub(super) bounds: Vec<GenericBound>,
    pub(super) implementations: Vec<u32>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Impl {
    pub(super) generics: Generics,
    pub(super) r#trait: Option<Path>,
    pub(super) r#for: Type,
    pub(super) items: Vec<u32>,
    pub(super) is_negative: bool,
    pub(super) is_synthetic: bool,
    pub(super) blanket_impl: Option<Type>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TypeAlias {
    pub(super) r#type: Type,
    pub(super) generics: Generics,
}

#[derive(Debug, Deserialize)]
pub(super) struct Static {
    pub(super) r#type: Type,
    pub(super) is_mutable: bool,
    pub(super) is_unsafe: bool,
    pub(super) expr: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct Constant {
    pub(super) expr: String,
    pub(super) value: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ProcMacro {
    pub(super) kind: MacroKind,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum MacroKind {
    Bang,
    Attr,
    Derive,
}

#[derive(Debug, Deserialize)]
pub(super) struct Generics {
    pub(super) params: Vec<GenericParam>,
    pub(super) where_predicates: Vec<WherePredicate>,
}

#[derive(Debug, Deserialize)]
pub(super) struct GenericParam {
    pub(super) name: String,
    pub(super) kind: GenericParamKind,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum GenericParamKind {
    Lifetime {
        outlives: Vec<String>,
    },
    Type {
        bounds: Vec<GenericBound>,
        default: Option<Type>,
        /// Written as `impl Trait` in an argument, not as a parameter.
        is_synthetic: bool,
    },
    Const {
        r#type: Type,
        default: Option<String>,
    },
}

#[derive(Debug, Deserialize)]
pub(super) enum WherePredicate {
    #[serde(rename = "bound_predicate")]
    Bound {
        r#type: Type,
        bounds: Vec<GenericBound>,
        generic_params: Vec<GenericParam>,
    },
    #[serde(rename = "lifetime_predicate")]
    Lifetime {
        lifetime: String,
        outlives: Vec<String>,
    },
    #[serde(rename = "eq_predicate")]
    Eq { lhs: Type, rhs: Term },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Term {
    Type(Type),
    Constant(Constant),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum GenericBound {
    TraitBound {
        r#trait: Path,
        generic_params: Vec<GenericParam>,
        modifier: BoundModifier,
    },
    Outlives(String),
    Use(IgnoredAny),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum BoundModifier {
    None,
    Maybe,
    MaybeConst,
}

#[derive(Debug, Deserialize)]
pub(super) struct Path {
    pub(super) path: String,
    pub(super) args: Option<GenericArgs>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum GenericArgs {
    AngleBracketed {
        args: Vec<GenericArg>,
        constraints: Vec<Constraint>,
    },
    Parenthesized {
        inputs: Vec<Type>,
        output: Option<Box<Type>>,
    },
    ReturnTypeNotation,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum GenericArg {
    Lifetime(String),
    Type(Type),
    Const(Constant),
    Infer,
}

#[derive(Debug, Deserialize)]
pub(super) struct Constraint {
    pub(super) name: String,
    pub(super) args: Option<GenericArgs>,
    pub(super) binding: Binding,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Binding {
    Equality(Term),
    Constraint(Vec<GenericBound>),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Type {
    ResolvedPath(Path),
    DynTrait(DynTrait),
    Generic(String),
    Primitive(String),
    FunctionPointer(Box<FunctionPointer>),
    Tuple(Vec<Type>),
    Slice(Box<Type>),
    Array {
        r#type: Box<Type>,
        len: String,
    },
    Pat {
        r#type: Box<Type>,
    },
    ImplTrait(Vec<GenericBound>),
    Infer,
    RawPointer {
        is_mutable: bool,
        r#type: Box<Type>,
    },
    BorrowedRef {
        lifetime: Option<String>,
        is_mutable: bool,
        r#type: Box<Type>,
    },
    QualifiedPath {
        name: String,
        args: Option<Box<GenericArgs>>,
        self_type: Box<Type>,
        r#trait: Option<Path>,
    },
}

#[derive(Debug, Deserialize)]
pub(super) struct DynTrait {
    pub(super) traits: Vec<PolyTrait>,
    pub(super) lifetime: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct PolyTrait {
    pub(super) r#trait: Path,
    pub(super) generic_params: Vec<GenericParam>,
}

#[derive(Debug, Deserialize)]
pub(super) struct FunctionPointer {
    pub(super) sig: FunctionSignature,
    pub(super) generic_params: Vec<GenericParam>,
    pub(super) header: FunctionHeader,
}

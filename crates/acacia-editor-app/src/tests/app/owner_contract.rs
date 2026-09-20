use syn::ext::IdentExt;
use syn::visit::{self, Visit};
use syn::{ExprPath, ExprStruct, ImplItem, Item, ItemConst, ItemImpl, ItemStatic, Type};

use super::production_modules::attributes_require_test;

#[derive(Default)]
pub(super) struct OwnerImplAudit {
    pub(super) inherent_methods: Vec<String>,
    pub(super) inherent_impl_count: usize,
    pub(super) trait_impl_count: usize,
    pub(super) direct_literals: usize,
    pub(super) constructor_delegations: usize,
}

impl OwnerImplAudit {
    pub(super) fn merge(&mut self, other: Self) {
        self.inherent_methods.extend(other.inherent_methods);
        self.inherent_impl_count += other.inherent_impl_count;
        self.trait_impl_count += other.trait_impl_count;
        self.direct_literals += other.direct_literals;
        self.constructor_delegations += other.constructor_delegations;
    }
}

struct OwnerTypeVisitor<'a> {
    owner: &'a str,
    found: bool,
}

impl<'ast> Visit<'ast> for OwnerTypeVisitor<'_> {
    fn visit_path_segment(&mut self, segment: &'ast syn::PathSegment) {
        if segment.ident.unraw() == self.owner {
            self.found = true;
        }
        visit::visit_path_segment(self, segment);
    }
}

fn type_mentions_owner(ty: &Type, owner: &str) -> bool {
    let mut visitor = OwnerTypeVisitor {
        owner,
        found: false,
    };
    visitor.visit_type(ty);
    visitor.found
}

fn impl_item_attributes(item: &ImplItem) -> &[syn::Attribute] {
    match item {
        ImplItem::Const(item) => &item.attrs,
        ImplItem::Fn(item) => &item.attrs,
        ImplItem::Type(item) => &item.attrs,
        ImplItem::Macro(item) => &item.attrs,
        _ => &[],
    }
}

fn item_attributes(item: &Item) -> &[syn::Attribute] {
    match item {
        Item::Const(item) => &item.attrs,
        Item::Enum(item) => &item.attrs,
        Item::ExternCrate(item) => &item.attrs,
        Item::Fn(item) => &item.attrs,
        Item::ForeignMod(item) => &item.attrs,
        Item::Impl(item) => &item.attrs,
        Item::Macro(item) => &item.attrs,
        Item::Mod(item) => &item.attrs,
        Item::Static(item) => &item.attrs,
        Item::Struct(item) => &item.attrs,
        Item::Trait(item) => &item.attrs,
        Item::TraitAlias(item) => &item.attrs,
        Item::Type(item) => &item.attrs,
        Item::Union(item) => &item.attrs,
        Item::Use(item) => &item.attrs,
        _ => &[],
    }
}

struct ConstructionVisitor<'a> {
    owner: &'a str,
    constructor: &'a str,
    direct_literals: usize,
    constructor_delegations: usize,
}

impl ConstructionVisitor<'_> {
    fn owner_name(&self, ident: &syn::Ident) -> bool {
        ident.unraw() == "Self" || ident.unraw() == self.owner
    }

    fn is_constructor_reference(&self, expression: &ExprPath) -> bool {
        if expression
            .path
            .segments
            .last()
            .is_none_or(|segment| segment.ident.unraw() != self.constructor)
        {
            return false;
        }
        if expression.qself.as_ref().is_some_and(|qself| {
            type_mentions_owner(&qself.ty, self.owner) || type_mentions_owner(&qself.ty, "Self")
        }) {
            return true;
        }
        expression
            .path
            .segments
            .iter()
            .rev()
            .nth(1)
            .is_some_and(|segment| self.owner_name(&segment.ident))
    }
}

impl<'ast> Visit<'ast> for ConstructionVisitor<'_> {
    fn visit_expr_path(&mut self, expression: &'ast ExprPath) {
        if self.is_constructor_reference(expression) {
            self.constructor_delegations += 1;
        }
        visit::visit_expr_path(self, expression);
    }

    fn visit_expr_struct(&mut self, expression: &'ast ExprStruct) {
        if expression
            .path
            .segments
            .last()
            .is_some_and(|segment| self.owner_name(&segment.ident))
        {
            self.direct_literals += 1;
        }
        visit::visit_expr_struct(self, expression);
    }

    fn visit_item(&mut self, _item: &'ast Item) {
        // A nested item has its own `Self` scope and is audited independently.
    }
}

struct OwnerImplVisitor<'a> {
    owner: &'a str,
    constructor: &'a str,
    audit: OwnerImplAudit,
}

impl<'ast> Visit<'ast> for OwnerImplVisitor<'_> {
    fn visit_item(&mut self, item: &'ast Item) {
        if !attributes_require_test(item_attributes(item)) {
            visit::visit_item(self, item);
        }
    }

    fn visit_item_impl(&mut self, item: &'ast ItemImpl) {
        if attributes_require_test(&item.attrs) {
            return;
        }
        if type_mentions_owner(&item.self_ty, self.owner) {
            if item.trait_.is_none() {
                self.audit.inherent_impl_count += 1;
            } else {
                self.audit.trait_impl_count += 1;
            }
            for impl_item in &item.items {
                if attributes_require_test(impl_item_attributes(impl_item)) {
                    continue;
                }
                assert!(
                    !matches!(impl_item, ImplItem::Macro(_)),
                    "{} uses an opaque production impl macro",
                    self.owner
                );
                if item.trait_.is_none() {
                    if let ImplItem::Fn(method) = impl_item {
                        self.audit
                            .inherent_methods
                            .push(method.sig.ident.unraw().to_string());
                    }
                }
                let mut construction = ConstructionVisitor {
                    owner: self.owner,
                    constructor: self.constructor,
                    direct_literals: 0,
                    constructor_delegations: 0,
                };
                construction.visit_impl_item(impl_item);
                self.audit.direct_literals += construction.direct_literals;
                self.audit.constructor_delegations += construction.constructor_delegations;
            }
        }
        for impl_item in &item.items {
            if !attributes_require_test(impl_item_attributes(impl_item)) {
                visit::visit_impl_item(self, impl_item);
            }
        }
    }
}

struct DirectOwnerLiteralVisitor<'a> {
    owner: &'a str,
    count: usize,
}

impl<'ast> Visit<'ast> for DirectOwnerLiteralVisitor<'_> {
    fn visit_item(&mut self, item: &'ast Item) {
        if !attributes_require_test(item_attributes(item)) {
            visit::visit_item(self, item);
        }
    }

    fn visit_impl_item(&mut self, item: &'ast ImplItem) {
        if !attributes_require_test(impl_item_attributes(item)) {
            visit::visit_impl_item(self, item);
        }
    }

    fn visit_expr_struct(&mut self, expression: &'ast ExprStruct) {
        if expression
            .path
            .segments
            .last()
            .is_some_and(|segment| segment.ident.unraw() == self.owner)
        {
            self.count += 1;
        }
        visit::visit_expr_struct(self, expression);
    }
}

pub(super) fn direct_owner_literal_count(source: &str, owner: &str) -> usize {
    let file = syn::parse_file(source).expect("parse owner source");
    let mut visitor = DirectOwnerLiteralVisitor { owner, count: 0 };
    visitor.visit_file(&file);
    visitor.count
}

struct ConstructorContextVisitor<'a> {
    owner: &'a str,
    constructor: &'a str,
    context: Option<String>,
    self_is_owner: bool,
    contexts: Vec<String>,
}

impl ConstructorContextVisitor<'_> {
    fn visit_in_context(&mut self, context: String, self_is_owner: bool, block: &syn::Block) {
        let previous_context = self.context.replace(context);
        let previous_self = std::mem::replace(&mut self.self_is_owner, self_is_owner);
        self.visit_block(block);
        self.context = previous_context;
        self.self_is_owner = previous_self;
    }

    fn expression_is_constructor(&self, expression: &ExprPath) -> bool {
        if expression
            .path
            .segments
            .last()
            .is_none_or(|segment| segment.ident.unraw() != self.constructor)
        {
            return false;
        }
        if expression.qself.as_ref().is_some_and(|qself| {
            type_mentions_owner(&qself.ty, self.owner)
                || (self.self_is_owner && type_mentions_owner(&qself.ty, "Self"))
        }) {
            return true;
        }
        expression
            .path
            .segments
            .iter()
            .rev()
            .nth(1)
            .is_some_and(|segment| {
                segment.ident.unraw() == self.owner
                    || (self.self_is_owner && segment.ident.unraw() == "Self")
            })
    }
}

impl<'ast> Visit<'ast> for ConstructorContextVisitor<'_> {
    fn visit_item(&mut self, item: &'ast Item) {
        if !attributes_require_test(item_attributes(item)) {
            visit::visit_item(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !attributes_require_test(&item.attrs) {
            self.visit_in_context(
                format!("fn::{}", item.sig.ident.unraw()),
                false,
                &item.block,
            );
        }
    }

    fn visit_item_impl(&mut self, item: &'ast ItemImpl) {
        if attributes_require_test(&item.attrs) {
            return;
        }
        let self_is_owner = type_mentions_owner(&item.self_ty, self.owner);
        let self_name = match item.self_ty.as_ref() {
            Type::Path(ty) => ty
                .path
                .segments
                .last()
                .map(|segment| segment.ident.unraw().to_string())
                .unwrap_or_else(|| "<impl>".to_string()),
            _ => "<impl>".to_string(),
        };
        for impl_item in &item.items {
            if attributes_require_test(impl_item_attributes(impl_item)) {
                continue;
            }
            match impl_item {
                ImplItem::Fn(method) => self.visit_in_context(
                    format!("{self_name}::{}", method.sig.ident.unraw()),
                    self_is_owner,
                    &method.block,
                ),
                ImplItem::Const(item) => {
                    let previous = self
                        .context
                        .replace(format!("{self_name}::{}", item.ident.unraw()));
                    let previous_self = std::mem::replace(&mut self.self_is_owner, self_is_owner);
                    self.visit_expr(&item.expr);
                    self.context = previous;
                    self.self_is_owner = previous_self;
                }
                _ => visit::visit_impl_item(self, impl_item),
            }
        }
    }

    fn visit_item_const(&mut self, item: &'ast ItemConst) {
        if attributes_require_test(&item.attrs) {
            return;
        }
        let previous = self
            .context
            .replace(format!("const::{}", item.ident.unraw()));
        let previous_self = std::mem::replace(&mut self.self_is_owner, false);
        self.visit_expr(&item.expr);
        self.context = previous;
        self.self_is_owner = previous_self;
    }

    fn visit_item_static(&mut self, item: &'ast ItemStatic) {
        if attributes_require_test(&item.attrs) {
            return;
        }
        let previous = self
            .context
            .replace(format!("static::{}", item.ident.unraw()));
        let previous_self = std::mem::replace(&mut self.self_is_owner, false);
        self.visit_expr(&item.expr);
        self.context = previous;
        self.self_is_owner = previous_self;
    }

    fn visit_expr_path(&mut self, expression: &'ast ExprPath) {
        if self.expression_is_constructor(expression) {
            self.contexts.push(
                self.context
                    .clone()
                    .unwrap_or_else(|| "<module>".to_string()),
            );
        }
        visit::visit_expr_path(self, expression);
    }
}

pub(super) fn constructor_contexts(source: &str, owner: &str, constructor: &str) -> Vec<String> {
    let file = syn::parse_file(source).expect("parse constructor source");
    let mut visitor = ConstructorContextVisitor {
        owner,
        constructor,
        context: None,
        self_is_owner: false,
        contexts: Vec::new(),
    };
    visitor.visit_file(&file);
    visitor.contexts.sort();
    visitor.contexts
}

pub(super) fn private_named_fields(source: &str, owner: &str) -> Vec<(String, String)> {
    let file = syn::parse_file(source).expect("parse owner source");
    let items = file
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Struct(item)
                if item.ident.unraw() == owner && !attributes_require_test(&item.attrs) =>
            {
                Some(item)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(items.len(), 1, "`{owner}` must have one production struct");
    let item = items[0];
    let syn::Fields::Named(fields) = &item.fields else {
        panic!("`{owner}` must have named fields");
    };
    fields
        .named
        .iter()
        .filter(|field| !attributes_require_test(&field.attrs))
        .map(|field| {
            assert!(
                matches!(field.vis, syn::Visibility::Inherited),
                "`{owner}` field must be private"
            );
            let name = field
                .ident
                .as_ref()
                .expect("named field")
                .unraw()
                .to_string();
            let Type::Path(ty) = &field.ty else {
                panic!("`{owner}::{name}` must use a direct owner type");
            };
            let ty = ty
                .path
                .segments
                .last()
                .expect("field type")
                .ident
                .unraw()
                .to_string();
            (name, ty)
        })
        .collect()
}

pub(super) fn audit_owner_impls(source: &str, owner: &str, constructor: &str) -> OwnerImplAudit {
    let file = syn::parse_file(source).expect("parse owner source");
    let mut visitor = OwnerImplVisitor {
        owner,
        constructor,
        audit: OwnerImplAudit::default(),
    };
    visitor.visit_file(&file);
    visitor.audit.inherent_methods.sort();
    visitor.audit
}

#[test]
fn owner_impl_audit_finds_extension_and_trait_factories_but_ignores_tests() {
    let audit = audit_owner_impls(
        r#"
            struct Owner { value: u8 }
            impl Owner {
                fn new() -> Self { Self { value: 1 } }
                #[cfg(test)] fn test_factory() -> Self { Self::new() }
            }
            impl Factory for Owner {
                fn fresh() -> Self { <Self>::new() }
            }
            impl Extension for &Owner {}
        "#,
        "Owner",
        "new",
    );
    assert_eq!(audit.inherent_methods, ["new"]);
    assert_eq!(audit.inherent_impl_count, 1);
    assert_eq!(audit.trait_impl_count, 2);
    assert_eq!(audit.direct_literals, 1);
    assert_eq!(audit.constructor_delegations, 1);
}

#[test]
fn constructor_context_audit_rejects_free_and_const_wrappers() {
    assert_eq!(
        constructor_contexts(
            "struct Owner; struct Root; \
             impl Root { fn compose() { <(Owner)>::new(); } } \
             fn wrap() -> Owner { Owner::new() } \
             const MAKE: fn() -> Owner = Owner::new;",
            "Owner",
            "new",
        ),
        ["Root::compose", "const::MAKE", "fn::wrap"]
    );
}

#[test]
fn owner_impl_audit_rejects_opaque_method_macros() {
    assert!(std::panic::catch_unwind(|| {
        audit_owner_impls(
            "struct Owner; impl Owner { generate_owner_methods!(); }",
            "Owner",
            "new",
        )
    })
    .is_err());
}

#[test]
fn private_field_audit_ignores_test_definitions_and_requires_one_production_owner() {
    let fields = private_named_fields(
        "#[cfg(test)] struct Owner { expected: Expected } \
         #[cfg(not(test))] struct Owner { \
             actual: Actual, extra: Extra, #[cfg(test)] pub ignored: Ignored \
         }",
        "Owner",
    );
    assert_eq!(
        fields,
        [
            ("actual".to_string(), "Actual".to_string()),
            ("extra".to_string(), "Extra".to_string()),
        ]
    );
}

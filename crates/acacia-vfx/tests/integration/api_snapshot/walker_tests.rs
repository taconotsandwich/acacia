use super::*;

fn sources(roots: &[(&str, &str)]) -> Crates {
    let mut modules = BTreeMap::new();
    let file = Path::new("lib.rs");
    for &(name, source) in roots {
        collect(
            syn::parse_file(source).unwrap().items,
            file,
            ModuleContext::mod_rs(file),
            vec![name.to_owned()],
            &mut modules,
        );
    }
    let mut crates = Crates { modules };
    crates.expand_macros();
    crates
}

#[test]
fn exported_macros_keep_the_defining_crate_through_nested_expansions() {
    let crates = sources(&[
        (
            "engine",
            r#"
            pub type Scalar = f32;
            mod hidden { pub trait Contract {} }
            macro_rules! methods {
                ($name:ident) => {
                    impl $name { pub fn value(&self) -> $crate::Scalar { self.value } }
                    impl $crate::hidden::Contract for $name {}
                };
            }
            macro_rules! component {
                ($name:ident) => {
                    pub struct $name { pub value: $crate::Scalar }
                    $crate::methods!($name);
                };
            }
        "#,
        ),
        (
            "particles",
            r#"
            macro_rules! component { ($name:ident) => { pub struct Wrong; }; }
            engine::component!(Emitter);
        "#,
        ),
    ]);
    let rendered = super::super::render(&crates);
    assert!(rendered.contains("// ==== crate engine ===="));
    assert!(rendered.contains("// ==== crate particles ===="));
    assert!(rendered.contains("pub struct Emitter"));
    assert!(rendered.contains("pub value: engine::Scalar"));
    assert!(rendered.contains("pub fn value(&self) -> engine::Scalar"));
    assert!(!rendered.contains("Contract"));
    assert!(!rendered.contains("Wrong"));
}

#[test]
fn cross_crate_exports_and_impl_targets_resolve_to_the_same_definition() {
    let crates = sources(&[
        (
            "engine",
            r#"
            mod types { pub struct Shared; }
            pub use types::Shared;
        "#,
        ),
        (
            "particles",
            r#"
            pub use engine::Shared;
            pub trait PublicContract {}
            impl PublicContract for engine::Shared {}
        "#,
        ),
    ]);
    let definition = crates
        .resolve(&vec!["engine".into()], &["Shared".into()])
        .unwrap();
    let export = crates
        .resolve(&vec!["particles".into()], &["Shared".into()])
        .unwrap();
    assert_eq!(
        super::super::item_ptr(&definition),
        super::super::item_ptr(&export)
    );
    let rendered = super::super::render(&crates);
    assert_eq!(rendered.matches("pub struct Shared;").count(), 2);
    assert_eq!(
        rendered
            .matches("impl PublicContract for engine::Shared")
            .count(),
        2
    );
}

#![forbid(unsafe_code)]

use acacia_script_rs::{NativeDataRegistry, NativeScriptRegistry, data};

#[data]
#[derive(Default)]
struct OnlyData {}

#[test]
fn linked_data_registers_without_any_script_types() {
    let mut scripts = NativeScriptRegistry::new();
    let mut data = NativeDataRegistry::new();
    scripts.register_linked(None).unwrap();
    data.register_linked().unwrap();
    assert!(scripts.is_empty());
    assert_eq!(data.len(), 1);
    assert_eq!(
        data.iter().next().unwrap().name().as_str(),
        "data_only::OnlyData"
    );
}

#[test]
fn linked_and_explicit_data_registration_match() {
    let records: Vec<_> = acacia_script_rs::__private::DATA_RECORD_BUILDERS
        .iter()
        .map(|build| build())
        .collect();
    let mut explicit = NativeDataRegistry::new();
    explicit.register_records(&records).unwrap();
    let mut linked = NativeDataRegistry::new();
    linked.register_linked().unwrap();
    assert_eq!(explicit.len(), 1);
    assert_eq!(linked.len(), explicit.len());
    for entry in explicit.iter() {
        let other = linked.get(entry.type_id()).unwrap();
        assert_eq!(entry.name(), other.name());
        assert_eq!(entry.catalog_id(), other.catalog_id());
        assert_eq!(entry.size(), other.size());
        assert_eq!(entry.align(), other.align());
        assert_eq!(entry.fields(), other.fields());
        assert!(core::ptr::fn_addr_eq(entry.construct(), other.construct()));
        assert!(core::ptr::fn_addr_eq(
            entry.deserialize(),
            other.deserialize()
        ));
    }
    let error = linked.register_linked().unwrap_err();
    assert!(matches!(
        error,
        acacia_script_rs::RegistryError::DuplicateDataType { .. }
    ));
    assert_eq!(error, explicit.register_records(&records).unwrap_err());
    assert_eq!(linked.len(), 1);
}

#[test]
fn linked_cross_kind_collision_leaves_both_registries_untouched() {
    use acacia_script_rs::__private::{deserialize_thunk, make_record};
    let record = make_record::<()>(
        "data_only::OnlyData",
        deserialize_thunk::<()>,
        [None; 11],
        [&[]; 5],
        &[],
    );
    let mut scripts = NativeScriptRegistry::new();
    scripts.register_records(&[record], None).unwrap();
    let mut data = NativeDataRegistry::new();
    let error =
        acacia_script_rs::register_linked_native(&mut scripts, &mut data, None).unwrap_err();
    assert!(matches!(
        error,
        acacia_script_rs::RegistryError::CrossKindCollision { .. }
    ));
    assert_eq!(scripts.len(), 1);
    assert!(data.is_empty());
}

#[test]
fn data_types_carry_no_component_enablement() {
    use core::marker::PhantomData;

    // Method resolution picks one probe trait, so the other stays unused.
    struct Probe<T>(PhantomData<T>);
    #[allow(dead_code)]
    trait Enableable {
        fn enableable(&self) -> bool {
            true
        }
    }
    impl<T: acacia_script_rs::__private::EnableableComponent> Enableable for Probe<T> {}
    #[allow(dead_code)]
    trait Plain {
        fn enableable(&self) -> bool {
            false
        }
    }
    impl<T> Plain for &Probe<T> {}

    assert!(!(&Probe::<OnlyData>(PhantomData)).enableable());
}

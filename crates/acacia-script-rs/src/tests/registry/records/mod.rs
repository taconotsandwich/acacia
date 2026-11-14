//! Persisted metadata discriminants and callback status conventions.

use super::*;

#[test]
fn abi_revision_is_pinned() {
    assert_eq!(SCRIPT_ABI_REVISION, 0x9E3D_5A61);
}

#[test]
fn claim_axis_constants_are_pinned_and_dense() {
    // The axis values are wire data (a plugin bakes them into its claims), so
    // they are pinned like discriminants: dense from zero, count one past the
    // last. Reordering any of these is an ABI break.
    assert_eq!(CLAIM_AXIS_COMPONENT_READ, 0);
    assert_eq!(CLAIM_AXIS_COMPONENT_WRITE, 1);
    assert_eq!(CLAIM_AXIS_RESOURCE_READ, 2);
    assert_eq!(CLAIM_AXIS_RESOURCE_WRITE, 3);
    assert_eq!(CLAIM_AXIS_EVENT_READ, 4);
    assert_eq!(CLAIM_AXIS_COUNT, 5);
}

#[test]
fn field_kind_discriminants_are_pinned_and_dense() {
    // The discriminant is the number editor-facing manifests write, so it is
    // pinned variant by variant: dense from zero, in declaration order.
    let kinds = [
        FieldKind::Bool,
        FieldKind::I8,
        FieldKind::I16,
        FieldKind::I32,
        FieldKind::I64,
        FieldKind::U8,
        FieldKind::U16,
        FieldKind::U32,
        FieldKind::U64,
        FieldKind::F32,
        FieldKind::F64,
        FieldKind::Char,
        FieldKind::String,
        FieldKind::Vec2,
        FieldKind::Vec3,
        FieldKind::Vec4,
        FieldKind::Quat,
        FieldKind::NodeRef,
        FieldKind::AssetRef,
        FieldKind::Table,
        FieldKind::Enum,
    ];
    for (expected, kind) in kinds.into_iter().enumerate() {
        assert_eq!(kind as u32, expected as u32);
    }
}

#[test]
fn field_container_discriminants_are_pinned_and_dense() {
    let containers = [
        FieldContainer::Single,
        FieldContainer::List,
        FieldContainer::Set,
        FieldContainer::Dictionary,
    ];
    for (expected, container) in containers.into_iter().enumerate() {
        assert_eq!(container as u32, expected as u32);
    }
}

#[test]
fn deserialize_status_ok_is_zero() {
    assert_eq!(DeserializeStatus::OK, DeserializeStatus(0));
    assert!(DeserializeStatus::OK.is_ok());
    assert!(!DeserializeStatus(1).is_ok());
}

#[test]
fn an_undeclared_access_axis_is_an_empty_slice() {
    // Declaring nothing on an axis is the empty list, which the record holds
    // directly - there is no null span to distinguish from it.
    let empty: AccessList = &[];
    assert!(empty.is_empty());
}

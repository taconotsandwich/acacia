extern crate self as acacia_ecs;
extern crate self as acacia_reflect;

use acacia_derive::{AcaciaSerialize, Component};

pub mod component {
    pub trait Component {
        fn name() -> &'static str;
    }
}

pub trait AcaciaSerialize {}

#[derive(Component)]
struct GenericComponent<T>
where
    T: Send + Sync + 'static,
{
    value: T,
}

#[derive(AcaciaSerialize)]
struct SerializableMarker<T>
where
    T: Send + Sync + 'static,
{
    value: T,
}

fn requires_marker<T: AcaciaSerialize>() {}

#[test]
fn component_derive_preserves_the_type_name_and_generic_constraints() {
    let component = GenericComponent { value: 7_u32 };

    assert_eq!(
        <GenericComponent<u32> as component::Component>::name(),
        "GenericComponent"
    );
    assert_eq!(component.value, 7);
}

#[test]
fn acacia_serialize_derive_implements_the_marker_for_generic_types() {
    requires_marker::<SerializableMarker<u32>>();

    let marker = SerializableMarker { value: 11_u32 };
    assert_eq!(marker.value, 11);
}

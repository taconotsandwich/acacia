extern crate self as acacia_ecs;

use acacia_derive::Component;

pub mod component {
    pub trait Component {
        fn name() -> &'static str;
    }
}

#[derive(Component)]
struct GenericComponent<T>
where
    T: Send + Sync + 'static,
{
    value: T,
}

#[test]
fn component_derive_preserves_the_type_name_and_generic_constraints() {
    let component = GenericComponent { value: 7_u32 };

    assert_eq!(
        <GenericComponent<u32> as component::Component>::name(),
        "GenericComponent"
    );
    assert_eq!(component.value, 7);
}

use super::*;
use crate::engine::EntityBits;
use proptest::prelude::*;

proptest! {
    #[test]
    fn entity_index_generation_proptest(index in 0u32..=u32::MAX, generation in 0u32..=u32::MAX) {
        let entity = Entity::new(index, generation);
        prop_assert_eq!(entity.index(), index);
        prop_assert_eq!(entity.generation(), generation);
    }
}

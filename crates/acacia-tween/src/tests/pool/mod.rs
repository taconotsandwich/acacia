use super::*;

#[test]
fn out_of_range_ids_are_rejected() {
    let mut pool = TweenPool::new(1);
    let bad = TweenId {
        index: 99,
        generation: 0,
    };
    assert!(!pool.free(bad));
    assert!(pool.get(bad).is_none());
    assert!(pool.get_mut(bad).is_none());
}

#[test]
fn tween_id_validity() {
    assert!(!TweenId::INVALID.is_valid());
    let mut pool = TweenPool::new(1);
    let id = pool.alloc(TweenData {
        entity: Entity::new(1, 1),
        property: crate::property::TweenProperty::UniformScale,
        value_from: TweenValue::F32(0.0),
        value_to: TweenValue::F32(1.0),
        elapsed: 0.0,
        duration: 1.0,
        ease_fn: crate::ease::EaseKind::Linear.func(),
        ease_kind: crate::ease::EaseKind::Linear,
        loop_mode: LoopMode::Once,
        loop_count: 0,
        delay: 0.0,
        completion: u32::MAX,
        state: TweenState::Active,
    });
    assert!(id.is_valid());
}

#[test]
fn tween_value_debug_prints_marker() {
    let v = TweenValue::F32(1.5);
    assert_eq!(format!("{:?}", v), "F32(1.5)");
}

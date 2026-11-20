use super::*;

#[test]
fn same_rate_keeps_distinct_dataset_types_and_releases_unowned_cache_storage() {
    let budget = MemoryBudget::default();
    let mut cache = Cache::default();
    let rate = 48_000;
    let first = cache
        .insert(rate, Arc::new([0.25_f32; 2]), &budget)
        .unwrap();
    let second = cache.insert(rate, Arc::new([1_u8; 2]), &budget).unwrap();
    let first_weak = Arc::downgrade(&first);
    let second_weak = Arc::downgrade(&second);
    let bytes = (2 * size_of::<(u32, Arc<dyn Any + Send + Sync>)>()) as u64;
    assert_eq!(budget.usage(None).reserved_bytes, bytes);
    assert_eq!(
        budget.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        bytes
    );

    let first_again = cache
        .insert(rate, Arc::new([0.75_f32; 2]), &budget)
        .unwrap();
    let second_again = cache.insert(rate, Arc::new([2_u8; 2]), &budget).unwrap();
    assert!(Arc::ptr_eq(&first, &first_again));
    assert!(Arc::ptr_eq(&second, &second_again));
    assert_eq!(*first_again, [0.25_f32; 2]);
    assert_eq!(*second_again, [1_u8; 2]);
    assert_eq!(budget.usage(None).reserved_bytes, bytes);
    drop((first_again, second_again));

    cache.collect();
    assert!(Arc::ptr_eq(&cache.get::<[f32; 2]>(rate).unwrap(), &first));
    assert!(Arc::ptr_eq(&cache.get::<[u8; 2]>(rate).unwrap(), &second));
    assert_eq!(budget.usage(None).reserved_bytes, bytes);

    drop(first);
    cache.collect();
    assert!(cache.get::<[f32; 2]>(rate).is_none());
    assert!(first_weak.upgrade().is_none());
    assert!(Arc::ptr_eq(&cache.get::<[u8; 2]>(rate).unwrap(), &second));
    assert_eq!(budget.usage(None).reserved_bytes, bytes);

    drop(second);
    cache.collect();
    assert!(cache.get::<[u8; 2]>(rate).is_none());
    assert!(second_weak.upgrade().is_none());
    assert_eq!(budget.usage(None).reserved_bytes, 0);
    assert_eq!(
        budget.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        0
    );
}

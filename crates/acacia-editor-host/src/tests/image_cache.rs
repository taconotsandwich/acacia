use super::*;

#[test]
fn the_least_recently_used_images_go_once_the_limit_is_passed() {
    let mut cache = ImageCache::new(100);
    assert!(cache.insert("a", 1, 40).is_empty());
    assert!(cache.insert("b", 2, 40).is_empty());
    assert_eq!(cache.get("a"), Some(1));

    assert_eq!(cache.insert("c", 3, 40), ["b"]);
    assert_eq!(
        (cache.get("a"), cache.get("b"), cache.get("c")),
        (Some(1), None, Some(3))
    );

    assert_eq!(cache.insert("d", 4, 100), ["a", "c"]);
}

#[test]
fn an_image_that_fills_the_limit_exactly_drops_nothing() {
    let mut cache = ImageCache::new(80);
    cache.insert("a", 1, 40);
    assert!(cache.insert("b", 2, 40).is_empty());
}

#[test]
fn an_image_larger_than_the_limit_stays_until_the_next_one() {
    let mut cache = ImageCache::new(10);
    assert!(cache.insert("large", 1, 40).is_empty());
    assert_eq!(cache.get("large"), Some(1));
    assert_eq!(cache.insert("small", 2, 4), ["large"]);
    assert!(cache.contains(&"small"));
}

#[test]
fn a_replaced_or_removed_image_no_longer_counts() {
    let mut cache = ImageCache::new(100);
    cache.insert("a", 1, 80);
    assert!(cache.insert("a", 2, 60).is_empty());
    assert!(cache.insert("b", 3, 40).is_empty());
    cache.retain(|key| *key == "b");
    assert!(!cache.contains(&"a"));
    assert!(cache.insert("c", 4, 60).is_empty());
    cache.clear();
    assert_eq!(cache.get("c"), None);
    assert!(cache.insert("d", 5, 50).is_empty());
    assert!(cache.insert("e", 6, 50).is_empty());
}

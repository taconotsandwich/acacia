use super::*;

#[test]
fn plugin_default_capacity() {
    assert_eq!(TweenPlugin::default().capacity, 4096);
}

#[test]
fn build_inserts_all_resources_when_absent() {
    let mut app = App::new();
    TweenPlugin { capacity: 64 }.build(&mut app);

    assert!(app.world.get_resource::<pool::TweenPool>().is_some());
    assert!(
        app.world
            .get_resource::<registry::TweenRegistry>()
            .is_some()
    );
    assert!(
        app.world
            .get_resource::<completion::CompletionTable>()
            .is_some()
    );
    assert!(
        app.world
            .get_resource::<completion::CompletionQueueFfi>()
            .is_some()
    );
}

#[test]
fn build_preserves_existing_resources() {
    // Pre-populate every resource so build() takes the `is_none() == false`
    // branches and leaves the existing instances untouched.
    let mut app = App::new();
    app.add_resource(pool::TweenPool::new(8));
    app.add_resource(registry::TweenRegistry::default());
    app.add_resource(completion::CompletionTable::new(2));
    app.add_resource(completion::CompletionQueueFfi::default());

    TweenPlugin { capacity: 64 }.build(&mut app);

    // The pre-sized pool/table survive (capacity 8 / 2, not 64 / 16).
    assert_eq!(
        app.world
            .get_resource::<completion::CompletionTable>()
            .unwrap()
            .capacity(),
        2
    );
}

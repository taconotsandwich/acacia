#[test]
fn a_binding_restores_whatever_was_bound_before() {
    assert!(UiPresentationProxy::bound().is_none());
    let write = set_text(UiElementId::NONE, "recorded");
    let execute_bound = || {
        UiPresentationProxy::bound()
            .expect("a proxy is bound")
            .execute(&write)
            .unwrap();
    };
    let outer = UiPresentationProxy::default();
    let inner = UiPresentationProxy::default();
    let outer_binding = outer.bind();
    {
        let _inner_binding = inner.bind();
        execute_bound();
    }
    execute_bound();
    assert_eq!(inner.take_recorded().len(), 1);
    assert_eq!(outer.take_recorded().len(), 1);
    drop(outer_binding);
    assert!(UiPresentationProxy::bound().is_none());
}

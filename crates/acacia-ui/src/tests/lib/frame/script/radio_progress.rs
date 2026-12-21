#[test]
fn radio_and_progress_values_match_across_direct_and_binding_writes() {
    let (mut world, canvas) = world(
        r#"<!DOCTYPE html><html><body><form><input id="a" type="radio" name="g" checked><input id="b" type="radio" name="g" acacia-bind-checked="chosen"></form><input id="standalone" type="radio" checked><input id="other" type="radio" checked><progress id="bar" max="10" acacia-bind-value="work"></progress></body></html>"#,
    );

    {
        let doc = document_from_world(&mut world, canvas);
        let a = doc.get_element_by_id("a").unwrap();
        let b = doc.get_element_by_id("b").unwrap();
        let bar = doc.get_element_by_id("bar").unwrap();
        let standalone = doc.get_element_by_id("standalone").unwrap();
        let other = doc.get_element_by_id("other").unwrap();

        assert_eq!(
            doc.set_binding(UIBindingId::from_name("chosen"), UIValue::Boolean(true)),
            Ok(true)
        );
        assert_eq!(
            doc.set_binding(UIBindingId::from_name("work"), UIValue::Number(5.0)),
            Ok(true)
        );
        assert_eq!(element_number(&bar), Ok(5.0));
        assert_eq!(set_element_number(&bar, 100.0), Ok(true));
        assert_eq!(element_number(&bar), Ok(10.0));
        assert!(b.checked());
        assert!(!a.checked());
        assert!(standalone.checked());
        assert!(other.checked());
    }
    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    assert!(doc.get_element_by_id("b").unwrap().checked());
    assert!(!doc.get_element_by_id("a").unwrap().checked());
    assert!(doc.get_element_by_id("standalone").unwrap().checked());
    assert!(doc.get_element_by_id("other").unwrap().checked());
    assert_eq!(element_number(&doc.get_element_by_id("bar").unwrap()), Ok(10.0));
}

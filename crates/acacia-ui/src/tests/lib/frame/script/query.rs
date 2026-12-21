// -----------------------------------------------------------------------
// Query: every element of a document a selector list matches
// -----------------------------------------------------------------------

/// Three rows, two of them labels, inside one authored list.
const ROWS: &str = concat!(
    r#"<!DOCTYPE html><html><body><div id="list">"#,
    r#"<label id="first" class="row">one</label>"#,
    r#"<label id="second" class="row muted">two</label>"#,
    r#"<div id="third" class="row">three</div>"#,
    r#"</div></body></html>"#,
);

#[test]
fn find_all_answers_every_match_in_document_order() {
    let (mut world, canvas) = world(ROWS);
    let doc = document_from_world(&mut world, canvas);
    let [first, second, third] = ["first", "second", "third"].map(|id| doc.get_element_by_id(id).unwrap().entity());

    assert_eq!(
        doc.query_selector_all(".row")
            .iter()
            .map(acacia_ui_mount::Element::entity)
            .collect::<Vec<_>>(),
        [first, second, third]
    );
    assert_eq!(
        doc.query_selector_all("#second, label.row")
            .iter()
            .map(acacia_ui_mount::Element::entity)
            .collect::<Vec<_>>(),
        [first, second],
        "each match is answered once, in document order"
    );
    assert!(
        doc.query_selector_all(".absent").is_empty(),
        "a selector that matches nothing returns an empty list"
    );
    assert_eq!(doc.query_selector(".row").map(|el| el.entity()), Some(first));
    assert!(doc.query_selector(".absent").is_none());
}

#[test]
fn find_all_sees_the_writes_before_it() {
    let (mut world, canvas) = world(ROWS);
    let third_entity = {
        let doc = document_from_world(&mut world, canvas);
        let third = doc.get_element_by_id("third").unwrap();
        assert!(doc.query_selector_all(".picked").is_empty());
        assert_eq!(third.class_list().add("picked"), Ok(true));
        assert_eq!(
            doc.query_selector_all(".row.picked")
                .iter()
                .map(acacia_ui_mount::Element::entity)
                .collect::<Vec<_>>(),
            [third.entity()]
        );
        third.entity()
    };
    frame(&mut world);

    assert_eq!(
        document_from_world(&mut world, canvas)
            .query_selector_all(".row.picked")
            .iter()
            .map(acacia_ui_mount::Element::entity)
            .collect::<Vec<_>>(),
        [third_entity]
    );
}

#[test]
fn find_all_handles_invalid_selector_and_unmounted_document() {
    let (mut world, canvas) = world(ROWS);
    {
        let doc = document_from_world(&mut world, canvas);
        assert!(doc.query_selector_all("label[").is_empty());
        assert!(doc.query_selector("label[").is_none());
    }
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(state.query_selector_all_in(&world, state.root(), "label["), None);
        assert_eq!(
            state.query_selector_all_in(&world, state.root(), ".absent"),
            Some(Vec::new())
        );
    }

    let unmounted = document_from_world(&mut world, Entity::PLACEHOLDER);
    assert!(!unmounted.is_mounted());
    assert!(unmounted.query_selector_all(".row").is_empty());
}

#[test]
fn scoped_query_selector_all_restricts_matches_to_descendants() {
    let (mut world, canvas) = world(ROWS);
    let doc = document_from_world(&mut world, canvas);
    let list = doc.get_element_by_id("list").unwrap();
    let first = doc.get_element_by_id("first").unwrap().entity();
    let second = doc.get_element_by_id("second").unwrap().entity();

    assert_eq!(
        doc.query_selector_all("label")
            .iter()
            .map(acacia_ui_mount::Element::entity)
            .collect::<Vec<_>>(),
        [first, second]
    );
    assert_eq!(
        list.query_selector_all("label")
            .iter()
            .map(acacia_ui_mount::Element::entity)
            .collect::<Vec<_>>(),
        [first, second]
    );
    assert!(
        list.query_selector_all("#list").is_empty(),
        "an element's own query_selector_all searches only its descendants"
    );
}

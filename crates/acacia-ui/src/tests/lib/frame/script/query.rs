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

/// The elements a served `FindAll` answered, read out of the snapshot's own
/// arena.
fn served_elements(world: &World, command: UICommandId) -> Vec<Entity> {
    let UICommandResultValueData::Elements(list) = served(world, command) else {
        panic!("expected an element list");
    };
    arena_slice(snapshot(world).arena(), list)
        .expect("published elements name the snapshot's own arena")
        .into_iter()
        .map(u64_to_entity)
        .collect()
}

/// One `FindAll` command for `selector`, written into `writer`'s arena.
fn find_all_command(
    writer: &mut acacia_ui_api::UIMessageWriter,
    document_instance: acacia_ui_api::UIDocumentInstanceId,
    selector: &str,
) -> acacia_ui_api::UIPresentationCommandData {
    acacia_ui_api::UIPresentationCommandData::FindAll(acacia_ui_api::UICommandFindAll {
        command: UICommandId::new(1),
        document_instance,
        selector: writer.push_str(selector).unwrap(),
    })
}

#[test]
fn find_all_answers_every_match_in_document_order() {
    let (mut world, canvas) = world(ROWS);
    let instance = collection_instance(&world, canvas);
    let (rows, listed, nothing) = queue(&mut world, |commands| {
        (
            commands.find_all(instance, ".row"),
            commands.find_all(instance, "#second, label.row"),
            commands.find_all(instance, ".absent"),
        )
    });
    frame(&mut world);
    let [first, second, third] =
        ["first", "second", "third"].map(|id| element(&world, canvas, id));
    assert_eq!(served_elements(&world, rows), [first, second, third]);
    assert_eq!(
        served_elements(&world, listed),
        [first, second],
        "each match is answered once, in document order"
    );
    assert_eq!(
        served(&world, nothing),
        UICommandResultValueData::Elements(acacia_ui_api::UISliceRef::EMPTY),
        "a selector that matches nothing is served an empty list"
    );
}

#[test]
fn find_all_sees_the_writes_queued_before_it() {
    let (mut world, canvas) = world(ROWS);
    let instance = collection_instance(&world, canvas);
    let third = element(&world, canvas, "third");
    let (before, after) = queue(&mut world, |commands| {
        let before = commands.find_all(instance, ".picked");
        commands.set_class(third, "picked", true);
        (before, commands.find_all(instance, ".row.picked"))
    });
    frame(&mut world);
    assert!(served_elements(&world, before).is_empty());
    assert_eq!(served_elements(&world, after), [third]);
}

#[test]
fn find_all_refuses_a_source_that_is_no_selector_and_a_document_that_is_absent() {
    let (mut world, canvas) = world(ROWS);
    let instance = collection_instance(&world, canvas);
    let absent = acacia_ui_api::UIDocumentInstanceId::new(u64::MAX);
    let (broken, foreign) = queue(&mut world, |commands| {
        (
            commands.find_all(instance, "label["),
            commands.find_all(absent, ".row"),
        )
    });
    frame(&mut world);
    assert_eq!(refused(&world, broken), UICommandError::WrongValueKind);
    assert_eq!(refused(&world, foreign), UICommandError::UnknownElement);
}

#[test]
fn a_direct_find_all_answer_owns_the_elements_it_names() {
    let (mut world, canvas) = world(ROWS);
    let instance = collection_instance(&world, canvas);
    let read = batch(|writer| vec![find_all_command(writer, instance, "label")]);
    let answer = crate::execute_presentation_message(&mut world, &read, &mut |_| None).expect("the batch decodes");
    let message = acacia_ui_api::UIMessage::parse(&answer).expect("the answer is a message");
    let root: acacia_ui_api::UIDirectResult = message.root().expect("a direct result");
    let result = message.element(root.results, 0).expect("one result");
    let UICommandResultValueData::Elements(list) = result.value.data().expect("a value decodes")
    else {
        panic!("expected an element list");
    };
    assert_eq!(
        message.list(list),
        Ok(vec![
            entity_to_u64(element(&world, canvas, "first")),
            entity_to_u64(element(&world, canvas, "second")),
        ]),
        "the elements are in the answer itself, not in the arena the command ran with"
    );
}

#[test]
fn a_proxy_leaves_find_all_to_the_world() {
    let (world, canvas) = world(ROWS);
    let instance = collection_instance(&world, canvas);
    let (_, proxy) = presenting(&world, canvas);
    let read = batch(|writer| vec![find_all_command(writer, instance, ".row")]);
    assert_eq!(
        proxy.execute(&read),
        Err(UIProxyError::NeedsWorld(
            acacia_ui_api::UIPresentationCommandKind::FindAll
        ))
    );
}

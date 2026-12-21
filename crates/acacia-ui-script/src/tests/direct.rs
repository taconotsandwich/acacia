// -----------------------------------------------------------------------
// Direct execution: one batch in, one owned answer out
// -----------------------------------------------------------------------

/// A label holding text and a multi-select list holding keyed items.
const DIRECT_DOC: &str = concat!(
    r#"<!DOCTYPE html><html><head>"#,
    r#"<template name="row"><div id="row" acacia-item-key="$key"></div></template>"#,
    r#"</head><body>"#,
    r#"<label id="note">old</label>"#,
    r#"<acacia-list-view id="tags" aria-multiselectable="true""#,
    r#" acacia-items="rows" acacia-item-template="row"></acacia-list-view>"#,
    r#"</body></html>"#,
);

/// The property value one direct read of `property` on `element` answers,
/// with the answer it lives in.
fn direct_read(world: &mut World, element: Entity, property: UIPropertyId) -> (Vec<u8>, UIPropertyValueData) {
    let read = batch(|_| {
        vec![UIPresentationCommandData::ReadControlProperty(UICommandTargetProperty {
            command: UICommandId::new(1),
            element: entity_to_u64(element),
            property,
        })]
    });
    let answer = execute_presentation_message(world, &read, &mut |_| None).expect("the batch decodes");
    let message = UIMessage::parse(&answer).expect("the answer is a message");
    let root: UIDirectResult = message.root().expect("a direct result");
    let result = message.element(root.results, 0).expect("one result");
    assert_eq!(result.command, UICommandId::new(1));
    let acacia_ui_api::UICommandResultValueData::Property(value) = result.value.data().expect("a value decodes") else {
        panic!("a property read answers a property value");
    };
    let value = value.data().expect("a property decodes");
    (answer, value)
}

#[test]
fn a_direct_answer_owns_the_text_it_carries() {
    let (mut world, canvas) = world(DIRECT_DOC);
    let note = element(&world, canvas, "note");

    let (answer, value) = direct_read(&mut world, note, UIPropertyId::TEXT);
    let UIPropertyValueData::String(text) = value else {
        panic!("text reads as a string");
    };
    let message = UIMessage::parse(&answer).expect("the answer is a message");
    assert_eq!(
        message.string(text),
        Ok("old"),
        "the text is in the answer itself, not in the arena the command ran with"
    );
}

#[test]
fn a_direct_answer_owns_the_selected_keys_and_their_text() {
    let (mut world, canvas) = world(DIRECT_DOC);
    let tags = element(&world, canvas, "tags");
    let mounted = instance(&world, canvas);
    let rows = UICollectionId::from_name("rows");
    queue(&mut world, |commands| {
        let a = commands.text_key("alpha");
        let b = commands.text_key("beta");
        let records = [commands.record(a, &[]), commands.record(b, &[])];
        commands.replace_collection(mounted, rows, &records);
        commands.set_selected_keys(tags, &[a, b]);
    });
    frame(&mut world);

    let (answer, value) = direct_read(&mut world, tags, UIPropertyId::SELECTED_KEYS);
    let UIPropertyValueData::CollectionKeyList(keys) = value else {
        panic!("selected keys read as a collection key list, got {value:?}");
    };
    let message = UIMessage::parse(&answer).expect("the answer is a message");
    let keys: Vec<UICollectionKey> = message.list(keys).expect("the keys are in the answer itself");
    assert_eq!(keys.len(), 2);
    assert_eq!(message.string(keys[0].text), Ok("alpha"));
    assert_eq!(message.string(keys[1].text), Ok("beta"));
}

#[test]
fn control_property_commands_refuse_css_longhands_and_bind_only_state() {
    let (mut world, canvas) = world(DIRECT_DOC);
    let note = element(&world, canvas, "note");
    let opacity = acacia_ui_style::longhand_id("opacity").expect("opacity is a canonical longhand");

    let run = batch(|_| {
        vec![
            UIPresentationCommandData::ReadControlProperty(UICommandTargetProperty {
                command: UICommandId::new(1),
                element: entity_to_u64(note),
                property: opacity,
            }),
            UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
                command: UICommandId::new(2),
                element: entity_to_u64(note),
                property: opacity,
                value: UIPropertyValue::new(UIPropertyValueData::Number(0.5)),
            }),
            UIPresentationCommandData::ClearControlProperty(UICommandTargetProperty {
                command: UICommandId::new(3),
                element: entity_to_u64(note),
                property: opacity,
            }),
            UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
                command: UICommandId::new(4),
                element: entity_to_u64(note),
                property: UIPropertyId::STROKE_WIDTH,
                value: UIPropertyValue::new(UIPropertyValueData::Number(2.0)),
            }),
        ]
    });
    let answer = execute_presentation_message(&mut world, &run, &mut |_| None).expect("the batch decodes");
    let message = UIMessage::parse(&answer).expect("the answer is a message");
    let root: UIDirectResult = message.root().expect("a direct result");
    let results: Vec<_> = message.list(root.results).expect("results decode");
    assert_eq!(results[0].error.get(), Some(UICommandError::UnknownProperty));
    assert_eq!(results[1].error.get(), Some(UICommandError::UnknownProperty));
    assert_eq!(results[2].error.get(), Some(UICommandError::UnknownProperty));
    assert_eq!(results[3].error.get(), Some(UICommandError::PropertyNotWritable));
}

#[test]
fn a_color_input_reads_and_takes_its_value_as_a_colour_string() {
    let (mut world, canvas) = world(r##"<!DOCTYPE html>
<html><body><input type="color" id="tint" value="#00FF00"></body></html>"##);
    let tint = element(&world, canvas, "tint");
    let read = |world: &mut World| {
        let (answer, value) = direct_read(world, tint, UIPropertyId::VALUE);
        let UIPropertyValueData::String(text) = value else {
            panic!("a color input's value reads as a string, got {value:?}");
        };
        let message = UIMessage::parse(&answer).expect("the answer is a message");
        message.string(text).expect("the text is in the answer").to_owned()
    };
    assert_eq!(read(&mut world), "#00ff00", "the value it was written with, sanitized");

    let run = batch(|writer| {
        let text = writer.push_str("rgb(0 0 255)").unwrap();
        vec![
            UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
                command: UICommandId::new(1),
                element: entity_to_u64(tint),
                property: UIPropertyId::VALUE,
                value: UIPropertyValue::new(UIPropertyValueData::String(text)),
            }),
            UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
                command: UICommandId::new(2),
                element: entity_to_u64(tint),
                property: UIPropertyId::VALUE,
                value: UIPropertyValue::new(UIPropertyValueData::Number(0.5)),
            }),
        ]
    });
    let answer = execute_presentation_message(&mut world, &run, &mut |_| None).expect("the batch decodes");
    let message = UIMessage::parse(&answer).expect("the answer is a message");
    let root: UIDirectResult = message.root().expect("a direct result");
    let results: Vec<_> = message.list(root.results).expect("results decode");
    assert_eq!(results[0].error.get(), None);
    assert!(results[1].error.get().is_some(), "a colour is no number");
    assert_eq!(read(&mut world), "#0000ff");
}

#[test]
fn a_file_input_reads_its_files_as_path_keys_and_takes_only_an_empty_value() {
    let (mut world, canvas) = world(concat!(
        r#"<!DOCTYPE html><html><body><input type="file" id="upload" multiple>"#,
        r#"<div id="card"></div></body></html>"#,
    ));
    let [upload, card] = ["upload", "card"].map(|id| element(&world, canvas, id));
    acacia_ui_mount::test_support::systems::with_canvas_mut(&mut world, canvas, |world, state| {
        let node = acacia_ui_mount::presentation::element_of(world, state, upload).expect("the input is mounted");
        let chosen = vec!["/docs/one.txt".into(), "/docs/two.txt".into()];
        assert!(acacia_ui_mount::systems::controls::file::choose(
            world, state, node, chosen
        ));
    });
    let files = |world: &mut World| {
        let (answer, value) = direct_read(world, upload, UIPropertyId::FILES);
        let UIPropertyValueData::CollectionKeyList(keys) = value else {
            panic!("files read as a collection key list, got {value:?}");
        };
        let message = UIMessage::parse(&answer).expect("the answer is a message");
        let keys: Vec<UICollectionKey> = message.list(keys).expect("the keys are in the answer itself");
        keys.iter()
            .map(|key| message.string(key.text).expect("each key is a path").to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(files(&mut world), ["/docs/one.txt", "/docs/two.txt"]);
    let queued = queue(&mut world, |commands| commands.get_files(upload));
    let Ok(UIPresentationCommandData::ReadControlProperty(read)) =
        world.resource::<UIPresentationCommands>().commands()[0].data()
    else {
        panic!("get_files queues a property read");
    };
    assert_eq!((read.command, read.property), (queued, UIPropertyId::FILES));
    let (answer, value) = direct_read(&mut world, upload, UIPropertyId::VALUE);
    let UIPropertyValueData::String(text) = value else {
        panic!("a file input's value reads as a string, got {value:?}");
    };
    let message = UIMessage::parse(&answer).expect("the answer is a message");
    assert_eq!(message.string(text), Ok("C:\\fakepath\\one.txt"));

    let run = batch(|writer| {
        let named = writer.push_str("C:\\fakepath\\three.txt").unwrap();
        let empty = writer.push_str("").unwrap();
        let write = |command: u64, element: Entity, text| {
            UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
                command: UICommandId::new(command),
                element: entity_to_u64(element),
                property: UIPropertyId::VALUE,
                value: UIPropertyValue::new(UIPropertyValueData::String(text)),
            })
        };
        vec![
            UIPresentationCommandData::ReadControlProperty(UICommandTargetProperty {
                command: UICommandId::new(1),
                element: entity_to_u64(card),
                property: UIPropertyId::FILES,
            }),
            write(2, upload, named),
            write(3, upload, empty),
        ]
    });
    let answer = execute_presentation_message(&mut world, &run, &mut |_| None).expect("the batch decodes");
    let message = UIMessage::parse(&answer).expect("the answer is a message");
    let root: UIDirectResult = message.root().expect("a direct result");
    let results: Vec<_> = message.list(root.results).expect("results decode");
    assert_eq!(results[0].error.get(), Some(UICommandError::WrongValueKind), "a div holds no files");
    assert_eq!(
        results[1].error.get(),
        Some(UICommandError::WrongValueKind),
        "a script names no file to hold"
    );
    assert_eq!(results[2].error.get(), None);
    assert!(files(&mut world).is_empty(), "the empty string empties it");
}

#[test]
fn a_direct_find_all_answer_owns_the_matched_element_list() {
    let (mut world, canvas) = world(concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<label id="first" class="tag">one</label>"#,
        r#"<label id="second" class="tag">two</label>"#,
        r#"</body></html>"#,
    ));
    let mounted = instance(&world, canvas);
    let first = element(&world, canvas, "first");
    let second = element(&world, canvas, "second");

    let run = batch(|writer| {
        let selector = writer.push_str(".tag").unwrap();
        vec![UIPresentationCommandData::FindAll(acacia_ui_api::UICommandFindAll {
            command: UICommandId::new(1),
            document_instance: mounted,
            selector,
        })]
    });
    let answer = execute_presentation_message(&mut world, &run, &mut |_| None).expect("the batch decodes");
    let message = UIMessage::parse(&answer).expect("the answer is a message");
    let root: UIDirectResult = message.root().expect("a direct result");
    let results: Vec<_> = message.list(root.results).expect("results decode");
    assert_eq!(results[0].error.get(), None);
    let UICommandResultValueData::Elements(list) = results[0].value.data().expect("value decodes") else {
        panic!("find_all answers an element list");
    };
    let found: Vec<u64> = message.list(list).expect("elements are in the answer itself");
    assert_eq!(found, [entity_to_u64(first), entity_to_u64(second)]);
}

#[test]
fn a_text_input_writes_its_value_as_a_string_while_a_non_text_control_refuses_it() {
    let (mut world, canvas) = world(concat!(
        r#"<!DOCTYPE html><html><body><input type="text" id="field" value="old">"#,
        r#"<div id="card"></div></body></html>"#,
    ));
    let [field, card] = ["field", "card"].map(|id| element(&world, canvas, id));

    let run = batch(|writer| {
        let updated = writer.push_str("updated").unwrap();
        let rejected = writer.push_str("nope").unwrap();
        let write = |command: u64, element: Entity, text| {
            UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
                command: UICommandId::new(command),
                element: entity_to_u64(element),
                property: UIPropertyId::VALUE,
                value: UIPropertyValue::new(UIPropertyValueData::String(text)),
            })
        };
        vec![write(1, field, updated), write(2, card, rejected)]
    });
    let answer = execute_presentation_message(&mut world, &run, &mut |_| None).expect("the batch decodes");
    let message = UIMessage::parse(&answer).expect("the answer is a message");
    let root: UIDirectResult = message.root().expect("a direct result");
    let results: Vec<_> = message.list(root.results).expect("results decode");
    assert_eq!(results[0].error.get(), None);
    assert_eq!(results[1].error.get(), Some(UICommandError::WrongValueKind));

    let (read_answer, value) = direct_read(&mut world, field, UIPropertyId::VALUE);
    let UIPropertyValueData::String(text) = value else {
        panic!("a text input's value reads as a string, got {value:?}");
    };
    let read_message = UIMessage::parse(&read_answer).expect("the answer is a message");
    assert_eq!(read_message.string(text), Ok("updated"));
}

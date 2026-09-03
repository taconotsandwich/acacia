// ---------------------------------------------------------------------------
// Binding slots: what one name holds, and what a batch does to it
// ---------------------------------------------------------------------------

/// A slot nothing has committed into.
const WIRE_NONE: u8 = 0;
/// A true or false state.
const WIRE_BOOLEAN: u8 = 1;
/// A finite real number.
const WIRE_NUMBER: u8 = 3;
/// Text, whose bytes are copied separately.
const WIRE_TEXT: u8 = 4;
/// Collection keys, which this surface names but does not carry.
const WIRE_KEYS: u8 = 6;

/// Mount a document binding one slot of each kind this surface carries and one
/// it does not, the way an import would.
fn mount_bound_document(world: &mut World) -> acacia_core::Entity {
    let canvas = world.spawn();
    let mut data = default_ffi_canvas();
    data.document_id = [4; 16];
    assert_eq!(
        unsafe { acacia_ui_canvas_add(FfiEntity::from(canvas), &data) },
        StatusCode::Ok
    );

    let loader = acacia_ui::UIDocumentLoader;
    let mut context = LoadContext::new(acacia_core::AssetId::new());
    let bytes = compiled_document(concat!(
        r#"<html><body>"#,
        r#"<label id="score" data-bind-text="score">0</label>"#,
        r#"<slider id="volume" min="0" max="10" value="4" data-bind-value="level"></slider>"#,
        r#"<div id="panel" data-bind-visible="shown"></div>"#,
        r#"<div id="menu" selection-mode="single" data-bind-selected-key="pick"></div>"#,
        r#"</body></html>"#,
    ));
    let document = loader.load(&bytes, &mut context).unwrap();
    let state =
        acacia_ui::systems::build_canvas_state_from_doc(&document, None, canvas_build_config());
    world
        .resource_mut::<acacia_ui::UiDocumentStore>()
        .insert(canvas, state);
    canvas
}

/// A record naming the slot `name` names and carrying nothing yet.
fn staged(name: &[u8], kind: u8) -> FfiUiBindingWrite {
    FfiUiBindingWrite {
        name_ptr: name.as_ptr(),
        name_len: name.len() as i32,
        kind,
        boolean: 0,
        integer: 0,
        number: 0.0,
        text_ptr: std::ptr::null(),
        text_len: 0,
        asset: [0; 16],
    }
}

/// A record writing `text` into the slot `name` names.
fn staged_text(name: &[u8], text: &[u8]) -> FfiUiBindingWrite {
    FfiUiBindingWrite {
        text_ptr: text.as_ptr(),
        text_len: text.len() as i32,
        ..staged(name, WIRE_TEXT)
    }
}

/// A record writing `number` into the slot `name` names.
fn staged_number(name: &[u8], number: f64) -> FfiUiBindingWrite {
    FfiUiBindingWrite {
        number,
        ..staged(name, WIRE_NUMBER)
    }
}

/// Apply `updates` as one transaction.
fn apply(canvas: acacia_core::Entity, updates: &[FfiUiBindingWrite]) -> StatusCode {
    unsafe {
        acacia_ui_bindings_apply(
            FfiEntity::from(canvas),
            updates.as_ptr(),
            updates.len() as i32,
        )
    }
}

/// What the slot `name` names holds, and the text it carries.
fn read_binding(
    canvas: acacia_core::Entity,
    name: &[u8],
) -> Result<(FfiUiBindingValue, String), StatusCode> {
    let mut value = FfiUiBindingValue {
        kind: 255,
        boolean: 0,
        integer: 0,
        number: 0.0,
        asset: [0; 16],
        text_len: -1,
    };
    let mut text = vec![0u8; 64];
    let status = unsafe {
        acacia_ui_bindings_read(
            FfiEntity::from(canvas),
            name.as_ptr(),
            name.len() as i32,
            &mut value,
            text.as_mut_ptr(),
            text.len() as i32,
        )
    };
    if status != StatusCode::Ok {
        return Err(status);
    }
    text.truncate(value.text_len.max(0) as usize);
    Ok((
        value,
        String::from_utf8(text).expect("the runtime holds UTF-8"),
    ))
}

#[test]
fn a_committed_slot_reports_what_was_written_into_it() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);
    let canvas = mount_bound_document(&mut world);

    let score = b"score";
    let level = b"level";
    let shown = b"shown";
    let mut visible = staged(shown, WIRE_BOOLEAN);
    visible.boolean = 1;
    assert_eq!(
        apply(
            canvas,
            &[
                staged_text(score, b"nine"),
                staged_number(level, 7.5),
                visible
            ],
        ),
        StatusCode::Ok
    );

    let (text, held) = read_binding(canvas, score).expect("the document declares score");
    assert_eq!((text.kind, held.as_str()), (WIRE_TEXT, "nine"));
    assert_eq!(
        text.text_len, 4,
        "a caller learns the whole length it needs"
    );
    let (number, _) = read_binding(canvas, level).expect("the document declares level");
    assert_eq!((number.kind, number.number), (WIRE_NUMBER, 7.5));
    let (flag, _) = read_binding(canvas, shown).expect("the document declares shown");
    assert_eq!((flag.kind, flag.boolean), (WIRE_BOOLEAN, 1));

    clear_world_ptr();
}

#[test]
fn a_slot_nothing_has_written_is_a_different_answer_from_an_empty_one() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);
    let canvas = mount_bound_document(&mut world);

    let score = b"score";
    let (empty, text) = read_binding(canvas, score).expect("the document declares score");
    assert_eq!((empty.kind, empty.text_len), (WIRE_NONE, 0));
    assert!(text.is_empty());

    assert_eq!(apply(canvas, &[staged_text(score, b"")]), StatusCode::Ok);
    let (written, text) = read_binding(canvas, score).expect("the document declares score");
    assert_eq!(
        (written.kind, written.text_len),
        (WIRE_TEXT, 0),
        "a slot holding no text still holds text"
    );
    assert!(text.is_empty());

    clear_world_ptr();
}

#[test]
fn a_batch_one_update_refuses_changes_nothing() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);
    let canvas = mount_bound_document(&mut world);

    let score = b"score";
    let level = b"level";
    assert_eq!(
        apply(canvas, &[staged_text(score, b"kept")]),
        StatusCode::Ok
    );
    assert_eq!(
        apply(
            canvas,
            &[
                staged_text(score, b"lost"),
                staged_number(level, f64::INFINITY),
            ],
        ),
        StatusCode::InvalidArgument,
        "a slider cannot hold an infinity, so the whole batch is refused"
    );

    let (value, text) = read_binding(canvas, score).expect("the document declares score");
    assert_eq!((value.kind, text.as_str()), (WIRE_TEXT, "kept"));
    let (level_value, _) = read_binding(canvas, level).expect("the document declares level");
    assert_eq!(level_value.kind, WIRE_NONE);

    clear_world_ptr();
}

#[test]
fn a_batch_naming_one_slot_twice_commits_the_last_value() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);
    let canvas = mount_bound_document(&mut world);

    let score = b"score";
    assert_eq!(
        apply(
            canvas,
            &[staged_text(score, b"first"), staged_text(score, b"last")],
        ),
        StatusCode::Ok
    );
    let (value, text) = read_binding(canvas, score).expect("the document declares score");
    assert_eq!((value.kind, text.as_str()), (WIRE_TEXT, "last"));
    assert_eq!(
        apply(canvas, &[]),
        StatusCode::Ok,
        "an empty batch is no mistake"
    );

    clear_world_ptr();
}

#[test]
fn a_key_slot_is_named_rather_than_spelled_as_something_else() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);
    let canvas = mount_bound_document(&mut world);

    let pick = b"pick";
    assert_eq!(
        apply(canvas, &[staged(pick, WIRE_KEYS)]),
        StatusCode::InvalidArgument,
        "this surface hands out no keys, so it takes none"
    );
    let (empty, _) = read_binding(canvas, pick).expect("the document declares pick");
    assert_eq!(empty.kind, WIRE_NONE);

    let state = world
        .resource_mut::<acacia_ui::UiDocumentStore>()
        .get_mut(canvas)
        .expect("the canvas is mounted");
    acacia_ui::set_presentation_binding(
        state,
        acacia_ui::UiBindingId::from_name("pick"),
        acacia_ui::UiBindingValue::CollectionKey(acacia_ui::UiSelectionKey::Integer(3)),
    )
    .expect("the document declares pick");

    let (keys, text) = read_binding(canvas, pick).expect("the document declares pick");
    assert_eq!((keys.kind, text.as_str()), (WIRE_KEYS, ""));

    clear_world_ptr();
}

#[test]
fn a_name_no_document_declares_is_refused_as_no_such_slot() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);
    let canvas = mount_bound_document(&mut world);

    assert_eq!(
        read_binding(canvas, b"nothing").expect_err("the document declares no such slot"),
        StatusCode::InvalidHandle
    );
    assert_eq!(
        read_binding(canvas, b"").expect_err("no name names a slot"),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        apply(canvas, &[staged_text(b"nothing", b"x")]),
        StatusCode::InvalidArgument,
        "a transaction naming a slot the document has not got is rejected whole"
    );

    clear_world_ptr();
}

#[test]
fn binding_calls_without_a_world_or_a_buffer_are_refused() {
    clear_world_ptr();
    let mut value = FfiUiBindingValue {
        kind: 0,
        boolean: 0,
        integer: 0,
        number: 0.0,
        asset: [0; 16],
        text_len: 0,
    };
    let name = b"score";
    assert_eq!(
        unsafe {
            acacia_ui_bindings_read(
                FfiEntity(1),
                name.as_ptr(),
                name.len() as i32,
                &mut value,
                std::ptr::null_mut(),
                0,
            )
        },
        StatusCode::InternalError
    );
    assert_eq!(
        unsafe { acacia_ui_bindings_apply(FfiEntity(1), std::ptr::null(), 0) },
        StatusCode::InternalError,
        "an empty batch still needs a world to be a transaction in"
    );

    let mut world = setup();
    set_world_ptr(&mut world as *mut World);
    let canvas = mount_bound_document(&mut world);
    assert_eq!(
        unsafe {
            acacia_ui_bindings_read(
                FfiEntity::from(canvas),
                name.as_ptr(),
                name.len() as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_ui_bindings_apply(FfiEntity::from(canvas), std::ptr::null(), 2) },
        StatusCode::InvalidArgument
    );

    clear_world_ptr();
}

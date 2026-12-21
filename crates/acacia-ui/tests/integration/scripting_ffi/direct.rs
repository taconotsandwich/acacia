use super::*;
use acacia_ffi_abi::Out;
use acacia_ui_api::*;
use acacia_ui_ffi::{
    acacia_ui_presentation_canvas_alive, acacia_ui_presentation_execute, acacia_ui_presentation_result_release,
};

fn call(writer: UIMessageWriter, commands: &[UIPresentationCommand]) -> Vec<u8> {
    let mut writer = writer;
    let list = writer.push_list(commands).unwrap();
    let input = writer
        .finish(&UIPresentationCommands {
            producing_frame: 0,
            commands: list,
        })
        .unwrap();
    let (status, pointer, len) = execute(&input);
    assert_eq!(status, StatusCode::Ok);
    // SAFETY: on Ok the export hands over a `len`-byte allocation that stays
    // valid until it is released.
    let bytes = unsafe { std::slice::from_raw_parts(pointer, len as usize) }.to_vec();
    assert_eq!(acacia_ui_presentation_result_release(pointer, len), StatusCode::Ok);
    bytes
}

/// Run one encoded batch through the export, returning its status and both
/// outputs.
fn execute(input: &[u8]) -> (StatusCode, *mut u8, i32) {
    let mut message = std::ptr::NonNull::dangling().as_ptr();
    let mut len = 0_i32;
    // SAFETY: `input` is readable for its whole length.
    let status = unsafe {
        acacia_ui_presentation_execute(
            input.as_ptr(),
            input.len() as i32,
            Out::from(&mut message),
            Out::from(&mut len),
        )
    };
    (status, message, len)
}

fn results(bytes: &[u8]) -> Vec<UICommandResult> {
    let message = UIMessage::parse(bytes).unwrap();
    assert_eq!(message.header().root_kind, UIMessageRootKind::DirectResult);
    message.list(message.root::<UIDirectResult>().unwrap().results).unwrap()
}

#[test]
fn direct_commands_resolve_handles_and_own_result_text() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let (canvas, _) = scope.with_mut(mount_test_document);
        let instance = scope.with_mut(|world| {
            world
                .resource::<acacia_ui_mount::UIDocumentStore>()
                .get(canvas)
                .unwrap()
                .document_instance()
        });
        let mut writer = UIMessageWriter::new(UIMessageRootKind::PresentationCommands);
        let authored_id = writer.push_str("label").unwrap();
        let lookup = call(
            writer,
            &[UIPresentationCommand::new(UIPresentationCommandData::TryFindElement(
                UICommandFindElement {
                    command: UICommandId::new(1),
                    document_instance: instance,
                    authored_id,
                },
            ))],
        );
        let UICommandResultValueData::Element(element) = results(&lookup)[0].value.data().unwrap() else {
            panic!("handle");
        };
        let mut writer = UIMessageWriter::new(UIMessageRootKind::PresentationCommands);
        let text = writer.push_str("Hero").unwrap();
        let response = call(
            writer,
            &[
                UIPresentationCommand::new(UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
                    command: UICommandId::new(1),
                    element,
                    property: UIPropertyId::TEXT,
                    value: UIPropertyValue::new(UIPropertyValueData::String(text)),
                })),
                UIPresentationCommand::new(UIPresentationCommandData::ReadControlProperty(
                    UICommandTargetProperty {
                        command: UICommandId::new(2),
                        element,
                        property: UIPropertyId::TEXT,
                    },
                )),
            ],
        );
        let answer = results(&response);
        assert!(answer.iter().all(|a| a.error.get().is_none()));
        let UICommandResultValueData::Property(value) = answer[1].value.data().unwrap() else {
            panic!("value");
        };
        let UIPropertyValueData::String(text) = value.data().unwrap() else {
            panic!("text");
        };
        assert_eq!(UIMessage::parse(&response).unwrap().string(text).unwrap(), "Hero");
        scope.with_mut(|world| {
            world.resource_mut::<acacia_ui_mount::UIDocumentStore>().remove(canvas);
        });
        let stale = call(
            UIMessageWriter::new(UIMessageRootKind::PresentationCommands),
            &[UIPresentationCommand::new(
                UIPresentationCommandData::ReadControlProperty(UICommandTargetProperty {
                    command: UICommandId::new(1),
                    element,
                    property: UIPropertyId::TEXT,
                }),
            )],
        );
        assert!(results(&stale)[0].error.is_present());
    })
    .expect("no world is bound");
}

#[test]
fn malformed_nested_reference_refuses_the_entire_batch_before_mutation() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let (canvas, _) = scope.with_mut(mount_test_document);
        let element = scope.with_mut(|world| {
            world
                .resource::<acacia_ui_mount::UIDocumentStore>()
                .get(canvas)
                .unwrap()
                .element_handle(world, "label")
                .unwrap()
        });
        let element_bits = acacia_events::entity_to_u64(element);
        for followup in [
            UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
                command: UICommandId::new(2),
                element: element_bits,
                property: UIPropertyId::TEXT_RANGES,
                value: UIPropertyValue::new(UIPropertyValueData::RangeList(UISliceRef::new(8, 1))),
            }),
            UIPresentationCommandData::TryFocusCollectionItem(UICommandCollectionFocus {
                command: UICommandId::new(2),
                element: element_bits,
                key: UICollectionKey::text(UIStringRef {
                    offset: u32::MAX,
                    byte_len: 1,
                }),
                local_id: UIStringRef::EMPTY,
            }),
            UIPresentationCommandData::TryFocusCollectionItem(UICommandCollectionFocus {
                command: UICommandId::new(2),
                element: element_bits,
                key: UICollectionKey::integer(0),
                local_id: UIStringRef {
                    offset: u32::MAX,
                    byte_len: 1,
                },
            }),
            UIPresentationCommandData::TryReplaceSelection(UICommandTargetText {
                command: UICommandId::new(2),
                element: element_bits,
                text: UIStringRef {
                    offset: u32::MAX,
                    byte_len: 1,
                },
            }),
        ] {
            let mut writer = UIMessageWriter::new(UIMessageRootKind::PresentationCommands);
            let text = writer.push_str("must not apply").unwrap();
            let commands = writer
                .push_list(&[
                    UIPresentationCommand::new(UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
                        command: UICommandId::new(1),
                        element: element_bits,
                        property: UIPropertyId::TEXT,
                        value: UIPropertyValue::new(UIPropertyValueData::String(text)),
                    })),
                    UIPresentationCommand::new(followup),
                ])
                .unwrap();
            let input = writer
                .finish(&UIPresentationCommands {
                    producing_frame: 0,
                    commands,
                })
                .unwrap();
            let (status, pointer, len) = execute(&input);
            assert_eq!(status, StatusCode::InvalidArgument);
            assert!(pointer.is_null());
            assert_eq!(len, 0);
            scope.with_mut(|world| {
                assert_eq!(
                    acacia_ui_mount::presentation_text(
                        world,
                        world
                            .resource::<acacia_ui_mount::UIDocumentStore>()
                            .get(canvas)
                            .unwrap(),
                        element
                    )
                    .unwrap(),
                    "old"
                );
            });
        }
    })
    .expect("no world is bound");
}

#[test]
fn direct_transport_checks_buffers_and_world_presence() {
    assert_eq!(
        // SAFETY: `out_message` and `out_len` are null, so `required(out_message)` returns before
        // `input` is read; the null `input` comes with length 0, which `slice` would also accept as
        // empty.
        unsafe { acacia_ui_presentation_execute(std::ptr::null(), 0, Out::null(), Out::null()) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_scripting_core::error_buffer::peek_last_error(),
        "out_message: null pointer"
    );
    let (status, pointer, _) = execute(&[0u8; 32]);
    assert_eq!(status, StatusCode::InternalError);
    assert!(pointer.is_null());
    assert_eq!(
        acacia_ui_presentation_result_release(std::ptr::null_mut(), 0),
        StatusCode::Ok
    );
}

#[test]
fn direct_input_errors_name_the_argument() {
    let mut message = std::ptr::null_mut::<u8>();
    let mut len = 0_i32;
    for (input_len, error) in [
        (5, "input: null pointer with length 5"),
        (-1, "input: negative length -1"),
    ] {
        // SAFETY: a null input with a nonzero length is refused before it is
        // read.
        let status = unsafe {
            acacia_ui_presentation_execute(
                std::ptr::null(),
                input_len,
                Out::from(&mut message),
                Out::from(&mut len),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_scripting_core::error_buffer::peek_last_error(), error);
    }
    // SAFETY: a zero length never reads the input.
    let status =
        unsafe { acacia_ui_presentation_execute(std::ptr::null(), 0, Out::from(&mut message), Out::from(&mut len)) };
    assert_eq!(status, execute(&[]).0, "a null input of length 0 is the empty batch");
    assert_eq!(status, StatusCode::InternalError, "and finds no world");
}

#[test]
fn direct_collection_projection_and_typed_selection_share_document_scoped_bindings() {
    let mut world = setup();
    let markup = r#"<!DOCTYPE html><html><head><template name="choice"><option id="option" acacia-item-key="$key" acacia-bind-text="$item.label"></option></template></head><body><select id="pick" multiple acacia-bind-selected-keys="chosen" acacia-items="choices" acacia-item-template="choice"></select></body></html>"#;
    let mut mounts = Vec::new();
    for _ in 0..2 {
        let mut context = LoadContext::new(acacia_core::AssetId::new());
        let document = acacia_ui_core::CompiledUIDocumentLoader
            .load(&compiled_document(markup), &mut context)
            .unwrap();
        let canvas = world.spawn();
        let state = acacia_ui_mount::systems::canvas_sync::build_canvas_state_from_doc(
            &mut world,
            canvas,
            &document,
            None,
            canvas_build_config(),
        );
        let view = state.element_handle(&world, "pick").unwrap();
        let instance = state.document_instance();
        world
            .resource_mut::<acacia_ui_mount::UIDocumentStore>()
            .insert(canvas, state);
        mounts.push((instance, view));
    }
    enter_world(&mut world, |_| {
        let (document_instance, view) = mounts[1];
        let view_bits = acacia_events::entity_to_u64(view);
        let mut writer = UIMessageWriter::new(UIMessageRootKind::PresentationCommands);
        let empty = UICollectionKey::text(writer.push_str("").unwrap());
        let keys = [UICollectionKey::integer(0), empty];
        let mut records = Vec::new();
        for (key, text) in keys.into_iter().zip(["zero", "empty"]) {
            let text = writer.push_str(text).unwrap();
            let fields = writer
                .push_list(&[UICollectionFieldValue {
                    field: UICollectionFieldId::from_name("label"),
                    value: UIValue::new(UIValueData::Text(text)),
                }])
                .unwrap();
            records.push(UICollectionRecord {
                key,
                parent: UIOptionCollectionKey::none(),
                fields,
            });
        }
        let records = writer.push_list(&records).unwrap();
        let selected = writer.push_list(&keys).unwrap();
        let authored_id = writer.push_str("option").unwrap();
        let response = call(
            writer,
            &[
                UIPresentationCommand::new(UIPresentationCommandData::ReplaceCollection(
                    UICommandCollectionRecords {
                        command: UICommandId::new(1),
                        document_instance,
                        collection: UICollectionId::from_name("choices"),
                        records,
                    },
                )),
                UIPresentationCommand::new(UIPresentationCommandData::TrySetBinding(UICommandBindingValue {
                    command: UICommandId::new(2),
                    document_instance,
                    binding: UIBindingId::from_name("chosen"),
                    value: UIValue::new(UIValueData::CollectionKeys(selected)),
                })),
                UIPresentationCommand::new(UIPresentationCommandData::ReadControlProperty(
                    UICommandTargetProperty {
                        command: UICommandId::new(3),
                        element: view_bits,
                        property: UIPropertyId::SELECTED_KEYS,
                    },
                )),
                UIPresentationCommand::new(UIPresentationCommandData::TryFindCollectionItem(UICommandFindItem {
                    command: UICommandId::new(4),
                    view: view_bits,
                    key: empty,
                    authored_id,
                })),
                UIPresentationCommand::new(UIPresentationCommandData::TryGetBinding(UICommandBinding {
                    command: UICommandId::new(5),
                    document_instance: mounts[0].0,
                    binding: UIBindingId::from_name("chosen"),
                })),
            ],
        );
        let answers = results(&response);
        assert!(answers.iter().all(|answer| answer.error.get().is_none()), "{answers:?}");
        let message = UIMessage::parse(&response).unwrap();
        let UICommandResultValueData::Property(value) = answers[2].value.data().unwrap() else {
            panic!("selection value")
        };
        let UIPropertyValueData::CollectionKeyList(selected) = value.data().unwrap() else {
            panic!("key list")
        };
        let selected = message.list(selected).unwrap();
        assert_eq!(selected, keys);
        let UICommandResultValueData::Element(option) = answers[3].value.data().unwrap() else {
            panic!("projected handle")
        };
        let text = call(
            UIMessageWriter::new(UIMessageRootKind::PresentationCommands),
            &[UIPresentationCommand::new(
                UIPresentationCommandData::ReadControlProperty(UICommandTargetProperty {
                    command: UICommandId::new(1),
                    element: option,
                    property: UIPropertyId::TEXT,
                }),
            )],
        );
        let UICommandResultValueData::Property(value) = results(&text)[0].value.data().unwrap() else {
            panic!("option text");
        };
        let UIPropertyValueData::String(text_ref) = value.data().unwrap() else {
            panic!("text")
        };
        assert_eq!(UIMessage::parse(&text).unwrap().string(text_ref).unwrap(), "empty");
        let UICommandResultValueData::Binding(binding) = answers[4].value.data().unwrap() else {
            panic!("binding")
        };
        assert_eq!(binding.value.data().unwrap(), UIValueData::None);
    })
    .expect("no world is bound");
}

/// A thread entered into no world presents through the proxy bound to it: it
/// reaches only the canvases forwarded to it, its writes are taken for the
/// thread holding the world, and what only that world can answer is refused.
#[test]
fn a_thread_without_a_world_presents_through_its_bound_proxy() {
    let mut world = setup();
    let canvas = enter_world(&mut world, |scope| {
        let (canvas, _) = scope.with_mut(mount_test_document);
        canvas
    })
    .expect("no world is bound");
    let label = world
        .resource::<acacia_ui_mount::UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .element_handle(&world, "label")
        .unwrap();
    let unpresented = world.spawn();
    let mut forwarder = acacia_ui_script::UIPresentationForwarder::default();
    forwarder.present(canvas);
    let forward = forwarder.forward(&world).unwrap();
    let reaches =
        |entity: acacia_core::Entity| bool::from(acacia_ui_presentation_canvas_alive(FfiEntity::from(entity)));
    assert!(!reaches(canvas), "without a world or a proxy nothing is reached");

    let proxy = acacia_ui_script::UIPresentationProxy::default();
    let binding = proxy.bind();
    proxy.receive(forward);
    assert!(reaches(canvas));
    assert!(!reaches(unpresented));
    let mut writer = UIMessageWriter::new(UIMessageRootKind::PresentationCommands);
    let text = writer.push_str("proxied").unwrap();
    let label_bits = acacia_events::entity_to_u64(label);
    let written = call(
        writer,
        &[UIPresentationCommand::new(
            UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
                command: UICommandId::new(1),
                element: label_bits,
                property: UIPropertyId::TEXT,
                value: UIPropertyValue::new(UIPropertyValueData::String(text)),
            }),
        )],
    );
    assert!(results(&written).iter().all(|result| result.error.get().is_none()));
    let mut writer = UIMessageWriter::new(UIMessageRootKind::PresentationCommands);
    let commands = writer
        .push_list(&[UIPresentationCommand::new(
            UIPresentationCommandData::ReadControlProperty(UICommandTargetProperty {
                command: UICommandId::new(2),
                element: label_bits,
                property: UIPropertyId::TEXT,
            }),
        )])
        .unwrap();
    let read = writer
        .finish(&UIPresentationCommands {
            producing_frame: 0,
            commands,
        })
        .unwrap();
    assert_eq!(execute(&read).0, StatusCode::Unsupported, "a live read needs the world");
    drop(binding);

    acacia_ui_script::apply_presentation_messages(&mut world, &proxy.take_recorded());
    let store = world.resource::<acacia_ui_mount::UIDocumentStore>();
    assert_eq!(
        acacia_ui_mount::presentation_text(&world, store.get(canvas).unwrap(), label).unwrap(),
        "proxied"
    );
}

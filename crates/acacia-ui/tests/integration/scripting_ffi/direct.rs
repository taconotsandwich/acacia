use std::cell::RefCell;
use std::rc::Rc;

use acacia_core::Entity;
use acacia_ffi_abi::Out;
use acacia_ui_api::value_codec::{
    decode_collection_keys, encode_collection_key, encode_collection_records, encode_value,
};
use acacia_ui_api::{
    UIBindingId, UICollectionField, UICollectionFieldId, UICollectionId, UICollectionKey, UICollectionRecord, UIValue,
};
use acacia_ui_ffi::{
    UIDomFallback, acacia_ui_binding_get, acacia_ui_binding_set, acacia_ui_collection_find_item,
    acacia_ui_collection_replace, acacia_ui_document_create_element, acacia_ui_document_get_element_by_id,
    acacia_ui_document_is_mounted, acacia_ui_element_append, acacia_ui_element_get_selected_keys,
    acacia_ui_element_get_text_content, acacia_ui_element_remove, acacia_ui_element_set_text_content,
    bind_dom_fallback,
};

use super::*;

fn read_text(canvas: Entity, element: Entity) -> Result<String, StatusCode> {
    let mut len = 0_u32;
    // SAFETY: zero-capacity probe writes only `len`.
    let probe = unsafe {
        acacia_ui_element_get_text_content(
            FfiEntity::from(canvas),
            FfiEntity::from(element),
            std::ptr::null_mut(),
            0,
            Out::from(&mut len),
        )
    };
    if probe != StatusCode::Ok {
        return Err(probe);
    }
    let mut buf = vec![0_u8; len as usize];
    let mut written = 0_u32;
    // SAFETY: `buf` holds `len` writable bytes.
    let status = unsafe {
        acacia_ui_element_get_text_content(
            FfiEntity::from(canvas),
            FfiEntity::from(element),
            buf.as_mut_ptr(),
            buf.len() as i32,
            Out::from(&mut written),
        )
    };
    if status != StatusCode::Ok {
        return Err(status);
    }
    assert_eq!(written, len);
    Ok(String::from_utf8(buf).expect("UTF-8 text"))
}

fn write_text(canvas: Entity, element: Entity, text: &str) -> Result<bool, StatusCode> {
    let mut changed = 0_u8;
    // SAFETY: `text` is valid UTF-8 for `text.len()` bytes.
    let status = unsafe {
        acacia_ui_element_set_text_content(
            FfiEntity::from(canvas),
            FfiEntity::from(element),
            text.as_ptr(),
            text.len() as i32,
            Out::from(&mut changed),
        )
    };
    if status != StatusCode::Ok {
        return Err(status);
    }
    Ok(changed != 0)
}

#[test]
fn per_call_dom_exports_resolve_elements_mutate_text_and_reject_stale_handles() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let (canvas, _) = scope.with_mut(mount_test_document);
        let mut element = FfiEntity(0);
        // SAFETY: `"label"` is valid UTF-8 for 5 bytes.
        let status = unsafe {
            acacia_ui_document_get_element_by_id(FfiEntity::from(canvas), b"label".as_ptr(), 5, Out::from(&mut element))
        };
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(element.0, 0);
        let label = Entity::from(element);

        assert_eq!(write_text(canvas, label, "Hero"), Ok(true));
        assert_eq!(read_text(canvas, label), Ok("Hero".to_owned()));

        // Dynamic topology via create_element / append / remove works through per-call FFI.
        let mut created = FfiEntity(0);
        assert_eq!(
            // SAFETY: `"span"` is valid UTF-8 for 4 bytes.
            unsafe {
                acacia_ui_document_create_element(FfiEntity::from(canvas), b"span".as_ptr(), 4, Out::from(&mut created))
            },
            StatusCode::Ok
        );
        let span = Entity::from(created);
        assert_eq!(write_text(canvas, span, "Dynamic"), Ok(true));
        assert_eq!(read_text(canvas, span), Ok("Dynamic".to_owned()));
        let mut panel = FfiEntity(0);
        assert_eq!(
            // SAFETY: `"panel"` is valid UTF-8 for 5 bytes.
            unsafe {
                acacia_ui_document_get_element_by_id(
                    FfiEntity::from(canvas),
                    b"panel".as_ptr(),
                    5,
                    Out::from(&mut panel),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(
            acacia_ui_element_append(FfiEntity::from(canvas), panel, created),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_ui_element_remove(FfiEntity::from(canvas), created),
            StatusCode::Ok
        );
        assert_eq!(read_text(canvas, span), Err(StatusCode::EntityDead));

        scope.with_mut(|world| {
            world.resource_mut::<acacia_ui_mount::UIDocumentStore>().remove(canvas);
        });
        assert_eq!(read_text(canvas, label), Err(StatusCode::EntityDead));
    })
    .expect("no world is bound");
}

#[test]
fn per_call_dom_exports_check_buffers_and_world_presence() {
    let dummy = FfiEntity(1);
    assert_eq!(
        // SAFETY: null `out_element` is checked before reading `id_ptr`.
        unsafe { acacia_ui_document_get_element_by_id(dummy, std::ptr::null(), 0, Out::null()) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_scripting_core::error_buffer::peek_last_error(),
        "out_element: null pointer"
    );

    let mut out = FfiEntity(0);
    for (len, error) in [(5, "id: null pointer with length 5"), (-1, "id: negative length -1")] {
        // SAFETY: bad length/null input is refused before dereference.
        let status = unsafe { acacia_ui_document_get_element_by_id(dummy, std::ptr::null(), len, Out::from(&mut out)) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_scripting_core::error_buffer::peek_last_error(), error);
    }

    // Without a world or fallback, document lookup returns InternalError.
    // SAFETY: empty length does not dereference null.
    let status = unsafe { acacia_ui_document_get_element_by_id(dummy, std::ptr::null(), 0, Out::from(&mut out)) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn per_call_collection_projection_and_typed_selection_share_document_scoped_bindings() {
    let mut world = setup();
    let markup = r#"<!DOCTYPE html><html><head><template name="choice"><option id="option" acacia-item-key="$key" acacia-bind-text="$item.label"></option></template></head><body><select id="pick" multiple acacia-bind-selected-keys="chosen" acacia-items="choices" acacia-item-template="choice"></select></body></html>"#;
    let mut mounts = Vec::new();
    for _ in 0..2 {
        let mut context = LoadContext::new(acacia_core::AssetId::new());
        let document = acacia_node::NodeAssetLoader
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
        world
            .resource_mut::<acacia_ui_mount::UIDocumentStore>()
            .insert(canvas, state);
        mounts.push((canvas, view));
    }
    enter_world(&mut world, |_| {
        let (canvas, view) = mounts[1];
        let keys = vec![UICollectionKey::Integer(0), UICollectionKey::Text(String::new())];
        let records: Vec<UICollectionRecord> = keys
            .iter()
            .cloned()
            .zip(["zero", "empty"])
            .map(|(key, text)| UICollectionRecord {
                key,
                parent: None,
                fields: vec![UICollectionField {
                    field: UICollectionFieldId::from_name("label"),
                    value: UIValue::Text(text.to_owned()),
                }],
            })
            .collect();
        let encoded_records = encode_collection_records(&records).unwrap();
        let mut changed = 0_u8;
        assert_eq!(
            // SAFETY: `encoded_records` is valid for its length.
            unsafe {
                acacia_ui_collection_replace(
                    FfiEntity::from(canvas),
                    UICollectionId::from_name("choices").value(),
                    encoded_records.as_ptr(),
                    encoded_records.len() as i32,
                    Out::from(&mut changed),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(changed, 1);

        let encoded_selected = encode_value(&UIValue::CollectionKeys(keys.clone())).unwrap();
        assert_eq!(
            // SAFETY: `encoded_selected` is valid for its length.
            unsafe {
                acacia_ui_binding_set(
                    FfiEntity::from(canvas),
                    UIBindingId::from_name("chosen").value(),
                    encoded_selected.as_ptr(),
                    encoded_selected.len() as i32,
                    Out::from(&mut changed),
                )
            },
            StatusCode::Ok
        );

        let mut needed = 0_u32;
        assert_eq!(
            // SAFETY: zero-cap probe writes only `needed`.
            unsafe {
                acacia_ui_element_get_selected_keys(
                    FfiEntity::from(canvas),
                    FfiEntity::from(view),
                    std::ptr::null_mut(),
                    0,
                    Out::from(&mut needed),
                )
            },
            StatusCode::Ok
        );
        let mut selected_buf = vec![0_u8; needed as usize];
        assert_eq!(
            // SAFETY: `selected_buf` has `needed` writable bytes.
            unsafe {
                acacia_ui_element_get_selected_keys(
                    FfiEntity::from(canvas),
                    FfiEntity::from(view),
                    selected_buf.as_mut_ptr(),
                    selected_buf.len() as i32,
                    Out::from(&mut needed),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(decode_collection_keys(&selected_buf).unwrap(), keys);

        let encoded_empty_key = encode_collection_key(&UICollectionKey::Text(String::new())).unwrap();
        let mut option = FfiEntity(0);
        assert_eq!(
            // SAFETY: `encoded_empty_key` and `"option"` match their lengths.
            unsafe {
                acacia_ui_collection_find_item(
                    FfiEntity::from(canvas),
                    FfiEntity::from(view),
                    encoded_empty_key.as_ptr(),
                    encoded_empty_key.len() as i32,
                    b"option".as_ptr(),
                    6,
                    Out::from(&mut option),
                )
            },
            StatusCode::Ok
        );
        assert_ne!(option.0, 0);
        assert_eq!(read_text(canvas, Entity::from(option)), Ok("empty".to_owned()));

        // The other mounted canvas keeps its own binding slot untouched.
        let mut has_value = 99_u8;
        let mut len = 99_u32;
        assert_eq!(
            // SAFETY: zero-cap probe writes only `has_value` and `len`.
            unsafe {
                acacia_ui_binding_get(
                    FfiEntity::from(mounts[0].0),
                    UIBindingId::from_name("chosen").value(),
                    Out::from(&mut has_value),
                    std::ptr::null_mut(),
                    0,
                    Out::from(&mut len),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(has_value, 0);
        assert_eq!(len, 0);
    })
    .expect("no world is bound");
}

struct TestFallback {
    canvas: Entity,
    label: Entity,
    writes: RefCell<Vec<(Entity, Entity, String)>>,
}

impl UIDomFallback for TestFallback {
    fn is_mounted(&self, canvas: Entity) -> bool {
        canvas == self.canvas
    }

    fn get_element_by_id(&self, canvas: Entity, id: &str) -> Option<Entity> {
        (canvas == self.canvas && id == "label").then_some(self.label)
    }

    fn set_text_content(&self, canvas: Entity, element: Entity, text: &str) -> Result<bool, StatusCode> {
        self.writes.borrow_mut().push((canvas, element, text.to_owned()));
        Ok(true)
    }
}

#[test]
fn a_thread_without_a_world_presents_through_its_bound_dom_fallback() {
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

    let reaches = |entity: Entity| {
        let mut mounted = 0_u8;
        assert_eq!(
            acacia_ui_document_is_mounted(FfiEntity::from(entity), Out::from(&mut mounted)),
            StatusCode::Ok
        );
        mounted != 0
    };
    assert!(!reaches(canvas), "without a world or a fallback nothing is reached");

    let fallback = Rc::new(TestFallback {
        canvas,
        label,
        writes: RefCell::new(Vec::new()),
    });
    let guard = bind_dom_fallback(Rc::clone(&fallback) as Rc<dyn UIDomFallback>);
    assert!(reaches(canvas));
    assert!(!reaches(unpresented));

    let mut found = FfiEntity(0);
    assert_eq!(
        // SAFETY: `"label"` is valid UTF-8 for 5 bytes.
        unsafe {
            acacia_ui_document_get_element_by_id(FfiEntity::from(canvas), b"label".as_ptr(), 5, Out::from(&mut found))
        },
        StatusCode::Ok
    );
    assert_eq!(found, FfiEntity::from(label));
    assert_eq!(write_text(canvas, label, "proxied"), Ok(true));
    assert_eq!(
        read_text(canvas, label),
        Err(StatusCode::Unsupported),
        "a live read needs the world"
    );
    drop(guard);

    for (target_canvas, target_el, text) in fallback.writes.borrow().iter() {
        acacia_ui_mount::UIDocumentStore::with_instance_mut(&mut world, *target_canvas, |world, state| {
            acacia_ui_mount::dom::ops::set_text_content(world, state, *target_el, text).unwrap()
        });
    }
    let store = world.resource::<acacia_ui_mount::UIDocumentStore>();
    assert_eq!(
        acacia_ui_mount::presentation_text(&world, store.get(canvas).unwrap(), label).unwrap(),
        "proxied"
    );
}

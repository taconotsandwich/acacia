use acacia_core::engine::EntityBits;
use std::cell::RefCell;
use std::mem::{align_of, offset_of, size_of};
use std::rc::Rc;

use acacia_core::Entity;
use acacia_ffi_abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};
use acacia_ui_api::event_codec::FFI_UI_EVENT_HEADER_SIZE;
use acacia_ui_api::{DomRect, UICommandError, UIDocumentInstanceId};

use super::*;
use crate::ffi_types::{FfiFfiDomRect, FfiFfiUIEvent};

#[test]
fn ffi_dom_rect_and_ui_event_layouts_match_codec_and_bindgen() {
    assert_eq!(size_of::<FfiDomRect>(), 16);
    assert_eq!(align_of::<FfiDomRect>(), 4);
    assert_eq!(size_of::<FfiFfiDomRect>(), size_of::<FfiDomRect>());
    assert_eq!(align_of::<FfiFfiDomRect>(), align_of::<FfiDomRect>());
    assert_eq!(offset_of!(FfiDomRect, x), 0);
    assert_eq!(offset_of!(FfiDomRect, y), 4);
    assert_eq!(offset_of!(FfiDomRect, width), 8);
    assert_eq!(offset_of!(FfiDomRect, height), 12);

    assert_eq!(size_of::<FfiFfiUIEvent>(), FFI_UI_EVENT_HEADER_SIZE);
    assert_eq!(size_of::<FfiFfiUIEvent>(), 168);
    assert_eq!(align_of::<FfiFfiUIEvent>(), 8);
    assert_eq!(offset_of!(FfiFfiUIEvent, target), 0);
    assert_eq!(offset_of!(FfiFfiUIEvent, current_target), 8);
    assert_eq!(offset_of!(FfiFfiUIEvent, canvas), 16);
    assert_eq!(offset_of!(FfiFfiUIEvent, frame), 24);
    assert_eq!(offset_of!(FfiFfiUIEvent, sequence), 32);
    assert_eq!(offset_of!(FfiFfiUIEvent, window), 40);
    assert_eq!(offset_of!(FfiFfiUIEvent, collection_view), 48);
    assert_eq!(offset_of!(FfiFfiUIEvent, collection_key_int), 56);
    assert_eq!(offset_of!(FfiFfiUIEvent, pointer_id), 64);
    assert_eq!(offset_of!(FfiFfiUIEvent, related_or_source), 72);
    assert_eq!(offset_of!(FfiFfiUIEvent, drop_target), 80);
    assert_eq!(offset_of!(FfiFfiUIEvent, modifiers), 88);
    assert_eq!(offset_of!(FfiFfiUIEvent, subject), 92);
    assert_eq!(offset_of!(FfiFfiUIEvent, event_type_offset), 96);
    assert_eq!(offset_of!(FfiFfiUIEvent, event_type_len), 100);
    assert_eq!(offset_of!(FfiFfiUIEvent, authored_id_offset), 104);
    assert_eq!(offset_of!(FfiFfiUIEvent, authored_id_len), 108);
    assert_eq!(offset_of!(FfiFfiUIEvent, collection_key_text_offset), 112);
    assert_eq!(offset_of!(FfiFfiUIEvent, collection_key_text_len), 116);
    assert_eq!(offset_of!(FfiFfiUIEvent, detail_offset), 120);
    assert_eq!(offset_of!(FfiFfiUIEvent, detail_len), 124);
    assert_eq!(offset_of!(FfiFfiUIEvent, f0), 128);
    assert_eq!(offset_of!(FfiFfiUIEvent, f1), 132);
    assert_eq!(offset_of!(FfiFfiUIEvent, f2), 136);
    assert_eq!(offset_of!(FfiFfiUIEvent, f3), 140);
    assert_eq!(offset_of!(FfiFfiUIEvent, f4), 144);
    assert_eq!(offset_of!(FfiFfiUIEvent, u0), 148);
    assert_eq!(offset_of!(FfiFfiUIEvent, u1), 152);
    assert_eq!(offset_of!(FfiFfiUIEvent, u2), 156);
    assert_eq!(offset_of!(FfiFfiUIEvent, flags), 160);
    assert_eq!(offset_of!(FfiFfiUIEvent, dispatch_phase), 161);
    assert_eq!(offset_of!(FfiFfiUIEvent, detail_kind), 162);
    assert_eq!(offset_of!(FfiFfiUIEvent, collection_key_kind), 163);
    assert_eq!(offset_of!(FfiFfiUIEvent, reserved), 164);
}

#[test]
fn resolve_state_works_without_world_and_returns_zero_when_empty() {
    let mut state_id = u32::MAX;
    // SAFETY: static byte slices match their declared lengths.
    unsafe {
        assert_eq!(
            acacia_ui_document_resolve_state(b"   ".as_ptr(), 3, Out::from(&mut state_id)),
            StatusCode::Ok
        );
        assert_eq!(state_id, 0);

        assert_eq!(
            acacia_ui_document_resolve_state(b"selected".as_ptr(), 8, Out::from(&mut state_id)),
            StatusCode::Ok
        );
        assert_ne!(state_id, 0);
        let first = state_id;
        assert_eq!(
            acacia_ui_document_resolve_state(b"selected".as_ptr(), 8, Out::from(&mut state_id)),
            StatusCode::Ok
        );
        assert_eq!(state_id, first);
    }
}

struct RecordingFallback {
    canvas: Entity,
    label: Entity,
    recorded: RefCell<Vec<String>>,
}

impl UIDomFallback for RecordingFallback {
    fn is_mounted(&self, canvas: Entity) -> bool {
        canvas == self.canvas
    }

    fn document_instance(&self, canvas: Entity) -> Option<UIDocumentInstanceId> {
        (canvas == self.canvas).then_some(UIDocumentInstanceId::new(77))
    }

    fn get_element_by_id(&self, canvas: Entity, id: &str) -> Option<Entity> {
        (canvas == self.canvas && id == "label").then_some(self.label)
    }

    fn set_text_content(&self, canvas: Entity, element: Entity, text: &str) -> Result<bool, StatusCode> {
        if canvas != self.canvas || element != self.label {
            return Err(StatusCode::EntityDead);
        }
        self.recorded.borrow_mut().push(text.to_owned());
        Ok(true)
    }

    fn get_bounding_client_rect(&self, canvas: Entity, element: Entity) -> Result<DomRect, StatusCode> {
        if canvas != self.canvas || element != self.label {
            return Err(ui_error_status(UICommandError::UnknownElement));
        }
        Ok(DomRect {
            x: 1.0,
            y: 2.0,
            width: 3.0,
            height: 4.0,
        })
    }

    fn scroll_offset(&self, canvas: Entity, element: Entity) -> Result<[f32; 2], StatusCode> {
        if canvas != self.canvas || element != self.label {
            return Err(ui_error_status(UICommandError::UnknownElement));
        }
        Ok([5.0, 6.0])
    }
}

#[test]
fn dom_fallback_handles_snapshot_queries_and_recorded_writes_and_rejects_live_reads() {
    let canvas = Entity::new(10, 1);
    let label = Entity::new(11, 1);
    let mut mounted = 99_u8;
    assert_eq!(
        acacia_ui_document_is_mounted(FfiEntity::from(canvas), Out::from(&mut mounted)),
        StatusCode::Ok
    );
    assert_eq!(mounted, 0);

    let fallback = Rc::new(RecordingFallback {
        canvas,
        label,
        recorded: RefCell::new(Vec::new()),
    });
    let _guard = bind_dom_fallback(Rc::clone(&fallback) as Rc<dyn UIDomFallback>);

    assert_eq!(
        acacia_ui_document_is_mounted(FfiEntity::from(canvas), Out::from(&mut mounted)),
        StatusCode::Ok
    );
    assert_eq!(mounted, 1);

    let mut instance = 0_u64;
    assert_eq!(
        acacia_ui_document_get_instance(FfiEntity::from(canvas), Out::from(&mut instance)),
        StatusCode::Ok
    );
    assert_eq!(instance, 77);

    let mut found = FfiEntity(0);
    let mut changed = 0_u8;
    let mut len = 0_u32;
    // SAFETY: static byte slices match their declared lengths.
    unsafe {
        assert_eq!(
            acacia_ui_document_get_element_by_id(FfiEntity::from(canvas), b"label".as_ptr(), 5, Out::from(&mut found),),
            StatusCode::Ok
        );
        assert_eq!(found, FfiEntity::from(label));

        assert_eq!(
            acacia_ui_element_set_text_content(
                FfiEntity::from(canvas),
                found,
                b"proxied".as_ptr(),
                7,
                Out::from(&mut changed),
            ),
            StatusCode::Ok
        );
        assert_eq!(changed, 1);

        // Live read requires the owning world -> Unsupported when fallback is bound.
        assert_eq!(
            acacia_ui_element_get_text_content(
                FfiEntity::from(canvas),
                found,
                core::ptr::null_mut(),
                0,
                Out::from(&mut len),
            ),
            StatusCode::Unsupported
        );
    }
    assert_eq!(fallback.recorded.borrow().as_slice(), &["proxied"]);
}

#[test]
fn where_an_element_is_comes_from_the_dom_fallback_when_no_world_is_entered() {
    let canvas = Entity::new(10, 1);
    let label = Entity::new(11, 1);
    let mut rect = FfiDomRect::default();
    let mut offset = FfiVec2 { x: 0.0, y: 0.0 };
    assert_eq!(
        acacia_ui_element_get_bounding_client_rect(
            FfiEntity::from(canvas),
            FfiEntity::from(label),
            Out::from(&mut rect)
        ),
        StatusCode::InternalError,
        "nothing is bound to answer"
    );

    let _guard = bind_dom_fallback(Rc::new(RecordingFallback {
        canvas,
        label,
        recorded: RefCell::new(Vec::new()),
    }));
    assert_eq!(
        acacia_ui_element_get_bounding_client_rect(
            FfiEntity::from(canvas),
            FfiEntity::from(label),
            Out::from(&mut rect)
        ),
        StatusCode::Ok
    );
    assert_eq!([rect.x, rect.y, rect.width, rect.height], [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(
        acacia_ui_element_get_scroll_offset(FfiEntity::from(canvas), FfiEntity::from(label), Out::from(&mut offset)),
        StatusCode::Ok
    );
    assert_eq!([offset.x, offset.y], [5.0, 6.0]);

    let missing = FfiEntity::from(Entity::new(12, 1));
    assert_eq!(
        acacia_ui_element_get_bounding_client_rect(FfiEntity::from(canvas), missing, Out::from(&mut rect)),
        StatusCode::EntityDead
    );
    assert_eq!(
        acacia_ui_element_get_scroll_offset(FfiEntity::from(canvas), missing, Out::from(&mut offset)),
        StatusCode::EntityDead
    );
}

#[test]
fn each_refused_ui_write_leaves_its_own_message() {
    let messages: Vec<String> = UICommandError::ALL
        .iter()
        .map(|&err| {
            let status = ui_error_status(err);
            let handle_is_dead = matches!(err, UICommandError::UnknownElement | UICommandError::StaleGeneration);
            let expected = if handle_is_dead {
                StatusCode::EntityDead
            } else {
                StatusCode::InvalidArgument
            };
            assert_eq!(status, expected, "{err:?}");
            assert_eq!(acacia_ui_last_error(), err as u32, "{err:?}");
            assert_eq!(acacia_ui_last_error(), u32::MAX, "a read error is forgotten");
            peek_last_error()
        })
        .collect();
    for (index, message) in messages.iter().enumerate() {
        assert!(!message.is_empty());
        assert!(!messages[..index].contains(message), "{message}");
    }
}

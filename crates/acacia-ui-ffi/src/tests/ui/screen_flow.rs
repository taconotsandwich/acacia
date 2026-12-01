use super::*;

#[test]
fn screen_flow_ffi_push_replace_pop_and_top_round_trip() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let base = scope.with_mut(|w| w.spawn());
        let modal = scope.with_mut(|w| w.spawn());
        let repl = scope.with_mut(|w| w.spawn());
        for e in [base, modal, repl] {
            let mut data = default_ffi_canvas();
            data.document_id = [3; 16];
            assert_eq!(acacia_ui_canvas_add(FfiEntity::from(e), Some(&data)), StatusCode::Ok);
        }

        let mut depth = -1_i32;
        assert_eq!(acacia_ui_screen_depth(0, Out::from(&mut depth)), StatusCode::Ok);
        assert_eq!(depth, 0);

        let mut top_canvas = u64::MAX;
        let mut top_id = u64::MAX;
        assert_eq!(
            acacia_ui_screen_top(0, Out::from(&mut top_canvas), Out::from(&mut top_id)),
            StatusCode::Ok
        );
        assert_eq!((top_canvas, top_id), (0, 0));

        let mut id1 = 0_u64;
        let map = b"UI";
        let name = b"pause";
        // SAFETY: static byte slices match their lengths and `out_screen_id` is writable.
        let status = unsafe {
            acacia_ui_screen_push(
                FfiEntity::from(modal),
                acacia_scripting_core::FfiBool::TRUE,
                acacia_scripting_core::FfiBool::TRUE,
                acacia_scripting_core::FfiBool::FALSE,
                5,
                map.as_ptr(),
                map.len() as i32,
                name.as_ptr(),
                name.len() as i32,
                Out::from(&mut id1),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(id1, 0);
        assert_eq!(acacia_ui_screen_depth(0, Out::from(&mut depth)), StatusCode::Ok);
        assert_eq!(depth, 1);

        let mut id2 = 0_u64;
        // SAFETY: zero-length strings may pass null pointers safely.
        let status = unsafe {
            acacia_ui_screen_replace(
                FfiEntity::from(repl),
                acacia_scripting_core::FfiBool::TRUE,
                acacia_scripting_core::FfiBool::TRUE,
                acacia_scripting_core::FfiBool::FALSE,
                0,
                core::ptr::null(),
                0,
                core::ptr::null(),
                0,
                Out::from(&mut id2),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(id2, id1);
        assert_eq!(acacia_ui_screen_depth(0, Out::from(&mut depth)), StatusCode::Ok);
        assert_eq!(depth, 1);
        assert_eq!(
            acacia_ui_screen_top(0, Out::from(&mut top_canvas), Out::from(&mut top_id)),
            StatusCode::Ok
        );
        assert_eq!((top_canvas, top_id), (FfiEntity::from(repl).0, id2));

        let mut popped = 0_u8;
        assert_eq!(acacia_ui_screen_pop(0, Out::from(&mut popped)), StatusCode::Ok);
        assert_eq!(popped, 1);
        assert_eq!(acacia_ui_screen_pop(0, Out::from(&mut popped)), StatusCode::Ok);
        assert_eq!(popped, 0);
    })
    .expect("no world bound");
}

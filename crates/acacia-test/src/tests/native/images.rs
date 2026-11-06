use super::*;

#[test]
fn capture_requests_preserve_order_and_validate_before_enqueuing() {
    let mut context = TestContext::default();
    context.capture_frame("before", None).unwrap();
    let tolerance = crate::ImageTolerance {
        channel_delta: 2,
        changed_pixel_ratio: 0.1,
    };
    context.capture_frame("after", Some(tolerance)).unwrap();
    assert!(
        context
            .capture_frame(
                "invalid",
                Some(crate::ImageTolerance {
                    changed_pixel_ratio: f64::NAN,
                    ..Default::default()
                })
            )
            .is_err()
    );
    let commands = context.drain_commands();
    assert_eq!(commands.len(), 2);
    let crate::TestCommand::CaptureFrame {
        name,
        compare,
        source,
    } = &commands[1]
    else {
        panic!("expected a frame capture request");
    };
    assert_eq!(name, "after");
    assert_eq!(*compare, Some(tolerance));
    assert_eq!(source.as_ref().unwrap().file, file!());
    assert!(source.as_ref().unwrap().line > 0);
    assert!(context.drain_commands().is_empty());
}

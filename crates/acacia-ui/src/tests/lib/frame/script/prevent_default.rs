// -----------------------------------------------------------------------
// Canceling what a heard action goes on to do
//
// An element that names a cancelable event in `acacia-on` holds the event's
// default for the frame's scripts. A cancel a script writes in `Update` is
// applied before the default pass in `LateUpdate`, so the default it names
// never runs.
// -----------------------------------------------------------------------

const CHECKBOX: &str = r#"<html><head><style>
html, body { margin: 0; }
#box { display: block; width: 40px; height: 20px; }
</style></head><body><input id="box" type="checkbox" acacia-on="click"></body></html>"#;

/// Hold the primary button down on `#box`, or let it go, for the next frame
/// to route.
fn pointer_on_box(world: &mut World, held: bool) {
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, [10.0, 10.0], if held { &["LeftButton"] } else { &[] });
}

fn box_checked(world: &World, canvas: Entity) -> bool {
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).expect("the canvas is mounted");
    let node = state.dom().query_selector("#box").expect("the document authors #box");
    state.is_checked(node)
}

#[test]
fn a_script_cancels_the_click_it_hears_before_the_click_toggles_the_box() {
    let (mut world, canvas) = world(CHECKBOX);
    for cancel in [true, false] {
        pointer_on_box(&mut world, true);
        frame(&mut world);
        pointer_on_box(&mut world, false);
        let mut prevented = None;
        frame_with(&mut world, |world| {
            let click = published(world)
                .into_iter()
                .find(|action| action.what() == (acacia_ui_api::UiEventId::Click, acacia_ui_api::UiEventPhase::End))
                .expect("the release clicks the box");
            assert!(click.cancelable());
            if cancel {
                prevented = Some(queue(world, |commands| commands.prevent_default(&click)));
            }
        });
        assert_eq!(box_checked(&world, canvas), !cancel);
        if let Some(command) = prevented {
            assert!(served_bool(&world, command), "the cancel reached the click's default");
        }
    }
}

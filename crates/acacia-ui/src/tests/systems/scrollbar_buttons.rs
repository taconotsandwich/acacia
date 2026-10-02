// -----------------------------------------------------------------------
// Scrollbar buttons, track presses and easing.
//
// A box may draw a button at either end of its bar, shown only while the bar
// is hovered, that a click moves the box a step with; may have a press beside
// the thumb drag the box rather than page it; and may ease the parts of its bar
// to a new look rather than jump. These cover each against what is painted and
// where the box goes, on a clock the test drives.
// -----------------------------------------------------------------------

/// [`STYLED_BAR`] with Slint's buttons, drag and easing, its button fills in
/// colours a test can tell apart. On the 100x50 box the strip runs x 86..100,
/// the buttons x 89..97 at y 4..10 and 40..46, and the 20-pixel thumb travels
/// 20 of the 40 pixels between the track's insets.
const EASED_BAR: &str = "scrollbar-size: 14px; scrollbar-thumb-size: 2px; \
    scrollbar-hover-thumb-size: 6px; scrollbar-thumb-inset: 4px; \
    scrollbar-track-inset: 5px; scrollbar-thumb-min-length: 16px; scrollbar-radius: 7px; \
    scrollbar-thumb-color: #ff0000; scrollbar-track-color: transparent; \
    scrollbar-hover-track-color: #00ff00; \
    scrollbar-button-shape: triangle; scrollbar-button-breadth: 8px; \
    scrollbar-button-length: 6px; scrollbar-button-inset: 4px; \
    scrollbar-button-radius: 1px; scrollbar-button-tip-radius: 1.5px; \
    scrollbar-button-color: #0000ff; scrollbar-hover-button-color: #ffff00; \
    scrollbar-active-button-color: #ff00ff; scrollbar-active-button-shrink: 2px; \
    scrollbar-button-step: 10px; scrollbar-track-press: drag; \
    scrollbar-transition: thumb-size 150ms ease-out 150ms, thumb-length 150ms ease-out, \
    button-color 150ms linear, button-width 150ms ease-out, \
    button-height 150ms ease-out 150ms;";

const BUTTON_REST: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const BUTTON_HOVER: [f32; 4] = [1.0, 1.0, 0.0, 1.0];
const BUTTON_ACTIVE: [f32; 4] = [1.0, 0.0, 1.0, 1.0];

/// On the strip, below the thumb at rest and clear of both buttons.
const ON_TRACK: [f32; 2] = [87.0, 33.0];
/// On the up and down buttons.
const ON_UP: [f32; 2] = [93.0, 7.0];
const ON_DOWN: [f32; 2] = [93.0, 43.0];
/// Inside the box, off its bar.
const OFF_BAR: [f32; 2] = [40.0, 33.0];

/// Put `world` on a clock that starts at zero, under a host that runs a frame
/// only when asked to.
fn bar_clock(world: &mut World) -> acacia_app::FrameDemand {
    world.insert_resource(acacia_app::Time::new());
    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    world.insert_resource(demand.clone());
    demand
}

/// Run one frame `secs` after the last with the pointer at `position` holding
/// `buttons`, paint it, and say whether it asked for the next frame at once.
fn bar_frame(
    world: &mut World,
    demand: &acacia_app::FrameDemand,
    secs: f32,
    position: [f32; 2],
    buttons: &[&str],
) -> bool {
    world
        .resource_mut::<acacia_app::Time>()
        .advance_seconds_before_schedule(secs);
    let _ = demand.take_work();
    pointer_at(world, position, buttons);
    ui_motion_frame_system(world);
    ui_paint_system(world);
    demand.has_update_work()
}

/// The one thumb painted, as `[x, y, width, height]`.
fn eased_thumb(world: &World) -> [f32; 4] {
    let thumbs = painted_in(world, STYLED_THUMB);
    assert_eq!(thumbs.len(), 1, "one thumb is painted, got {thumbs:?}");
    thumbs[0].0
}

fn ease_out(t: f32) -> f32 {
    acacia_ui_style::animation::ease(acacia_ui_style::TimingFunction::EaseOut, t)
}

fn close_to(actual: f32, expected: f32) -> bool {
    (actual - expected).abs() < 1e-3
}

fn all_close(actual: &[[f32; 2]], expected: &[[f32; 2]]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, e)| close_to(a[0], e[0]) && close_to(a[1], e[1]))
}

/// The centres of the circles each painted button shape is the hull of, by
/// the fill it is painted in, each list in reading order across then down.
fn button_centres(world: &World) -> Vec<([f32; 4], Vec<[f32; 2]>)> {
    let mut found: Vec<([f32; 4], Vec<[f32; 2]>)> = Vec::new();
    for vertex in &world.resource::<UiDrawList>().path_vertices {
        if vertex.position != vertex.center {
            continue;
        }
        let group = match found.iter().position(|(color, _)| *color == vertex.color) {
            Some(group) => group,
            None => {
                found.push((vertex.color, Vec::new()));
                found.len() - 1
            }
        };
        if !found[group].1.contains(&vertex.position) {
            found[group].1.push(vertex.position);
        }
    }
    for (_, centres) in &mut found {
        centres.sort_by(|a, b| a.partial_cmp(b).expect("a centre is a number"));
    }
    found
}

/// The centres of the down button's shape drawn `size` across and down,
/// centred in its box at 89,40.
fn down_centres(size: [f32; 2]) -> Vec<[f32; 2]> {
    let [width, height] = size;
    let origin = [89.0 + (8.0 - width) / 2.0, 40.0 + (6.0 - height) / 2.0];
    let mut centres: Vec<[f32; 2]> = [[1.0, 1.0], [7.0, 1.0], [4.0, 4.5]]
        .iter()
        .map(|point| {
            [
                origin[0] + point[0] * width / 8.0,
                origin[1] + point[1] * height / 6.0,
            ]
        })
        .collect();
    centres.sort_by(|a, b| a.partial_cmp(b).expect("a centre is a number"));
    centres
}

/// Put the box at `y` along its axis, as anything that scrolls it would.
fn scroll_viewport_to(world: &mut World, entity: acacia_core::Entity, y: f32) {
    let store = world.resource_mut::<UiDocumentStore>();
    let state = store.get_mut(entity).expect("the canvas is mounted");
    let node = state
        .find_authored_node("viewport")
        .expect("the test document authors the viewport");
    crate::systems::scroll::scroll_to(state, node, [0.0, y]);
}

#[test]
fn a_hovered_thumb_waits_then_eases_out_to_its_hover_depth() {
    let (mut world, _) = bar_canvas(EASED_BAR, HALF_ON_SCREEN);
    let demand = bar_clock(&mut world);
    assert!(!bar_frame(&mut world, &demand, 0.1, OFF_BAR, &[]));
    assert_eq!(eased_thumb(&world), [94.0, 5.0, 2.0, 20.0]);

    let asks = bar_frame(&mut world, &demand, 0.1, ON_TRACK, &[]);
    assert!(!asks, "a thumb waiting out its delay asks for no frame at once");
    assert!(
        demand.time_until_timed_frame().is_some(),
        "but asks for the frame its delay ends on"
    );
    assert_eq!(
        painted_in(&world, STYLED_HOVER_TRACK),
        vec![([86.0, 0.0, 14.0, 50.0], 7.0)],
        "the track is hovered at once"
    );
    assert_eq!(eased_thumb(&world), [94.0, 5.0, 2.0, 20.0]);

    assert!(!bar_frame(&mut world, &demand, 0.1, ON_TRACK, &[]));
    assert_eq!(
        eased_thumb(&world),
        [94.0, 5.0, 2.0, 20.0],
        "100 ms in, the thumb is still waiting"
    );

    // Halfway through the 150 ms after the 150 ms wait.
    assert!(bar_frame(&mut world, &demand, 0.125, ON_TRACK, &[]));
    let width = 2.0 + 4.0 * ease_out(0.5);
    let thumb = eased_thumb(&world);
    assert!(
        close_to(thumb[2], width) && close_to(thumb[0], 96.0 - width),
        "halfway, the thumb is {thumb:?}, not {width} wide"
    );

    assert!(
        !bar_frame(&mut world, &demand, 0.1, ON_TRACK, &[]),
        "a thumb at its hover depth asks for nothing"
    );
    assert_eq!(eased_thumb(&world), [90.0, 5.0, 6.0, 20.0]);
    assert!(!bar_frame(&mut world, &demand, 0.1, ON_TRACK, &[]));
}

#[test]
fn a_bar_left_while_it_thickens_thins_from_where_it_was_drawn() {
    let (mut world, _) = bar_canvas(EASED_BAR, HALF_ON_SCREEN);
    let demand = bar_clock(&mut world);
    bar_frame(&mut world, &demand, 0.1, OFF_BAR, &[]);
    bar_frame(&mut world, &demand, 0.1, ON_TRACK, &[]);
    bar_frame(&mut world, &demand, 0.225, ON_TRACK, &[]);
    let halfway = eased_thumb(&world)[2];
    assert!(close_to(halfway, 2.0 + 4.0 * ease_out(0.5)));

    bar_frame(&mut world, &demand, 0.0, OFF_BAR, &[]);
    assert!(painted_in(&world, STYLED_HOVER_TRACK).is_empty());
    bar_frame(&mut world, &demand, 0.1, OFF_BAR, &[]);
    assert!(
        close_to(eased_thumb(&world)[2], halfway),
        "the thumb waits where it was drawn when the pointer left"
    );
    assert!(bar_frame(&mut world, &demand, 0.125, OFF_BAR, &[]));
    let width = halfway + (2.0 - halfway) * ease_out(0.5);
    assert!(close_to(eased_thumb(&world)[2], width));
    assert!(!bar_frame(&mut world, &demand, 0.1, OFF_BAR, &[]));
    assert_eq!(eased_thumb(&world), [94.0, 5.0, 2.0, 20.0]);
}

#[test]
fn a_thumb_eases_to_a_new_length_and_is_placed_by_the_length_it_is_drawn_at() {
    let (mut world, entity) = bar_canvas(EASED_BAR, HALF_ON_SCREEN);
    let demand = bar_clock(&mut world);
    scroll_viewport_to(&mut world, entity, 15.0);
    bar_frame(&mut world, &demand, 0.1, OFF_BAR, &[]);
    // 15 of 50 pixels down, along 20 pixels of travel.
    assert_eq!(eased_thumb(&world), [94.0, 11.0, 2.0, 20.0]);

    // 50 of 80 pixels on screen: the thumb heads for 25 of the 40 pixels,
    // and the box has 30 pixels to travel.
    restyle(&mut world, entity, "content", "height", &px_value(80.0));
    let offset = offset_of(&world, entity, "#viewport")[1];
    let placed = |length: f32| 5.0 + (40.0 - length) * offset / 30.0;
    assert!(bar_frame(&mut world, &demand, 0.1, OFF_BAR, &[]));
    let thumb = eased_thumb(&world);
    assert!(
        close_to(thumb[3], 20.0) && close_to(thumb[1], placed(20.0)),
        "the length starts from where it was drawn, got {thumb:?}"
    );

    assert!(bar_frame(&mut world, &demand, 0.075, OFF_BAR, &[]));
    let length = 20.0 + 5.0 * ease_out(0.5);
    let thumb = eased_thumb(&world);
    assert!(
        close_to(thumb[3], length) && close_to(thumb[1], placed(length)),
        "halfway, the thumb is {thumb:?}: {length} long, placed by that length"
    );

    assert!(!bar_frame(&mut world, &demand, 0.1, OFF_BAR, &[]));
    let thumb = eased_thumb(&world);
    assert!(close_to(thumb[3], 25.0) && close_to(thumb[1], placed(25.0)));
}

#[test]
fn buttons_are_drawn_only_while_their_bar_is_hovered_at_either_end_of_it() {
    let (mut world, _) = bar_canvas(EASED_BAR, HALF_ON_SCREEN);
    assert_eq!(button_centres(&world), vec![], "a bar at rest draws no buttons");

    pointer_painted(&mut world, ON_TRACK, &[]);
    assert_eq!(
        button_centres(&world),
        vec![(
            BUTTON_REST,
            vec![
                [90.0, 9.0],
                [90.0, 41.0],
                [93.0, 5.5],
                [93.0, 44.5],
                [96.0, 9.0],
                [96.0, 41.0],
            ]
        )],
        "an 8x6 triangle pointing up 4 pixels in from the top, one pointing \
         down 4 pixels in from the bottom, each centred across the strip"
    );

    pointer_painted(&mut world, OFF_BAR, &[]);
    assert_eq!(button_centres(&world), vec![]);
}

#[test]
fn a_button_takes_its_hover_and_pressed_look() {
    let (mut world, _) = bar_canvas(EASED_BAR, HALF_ON_SCREEN);

    pointer_painted(&mut world, ON_DOWN, &[]);
    let centres = button_centres(&world);
    assert_eq!(centres.len(), 2);
    assert_eq!(centres[0].0, BUTTON_REST, "the button not under the pointer rests");
    assert_eq!(centres[1].0, BUTTON_HOVER);
    assert!(all_close(&centres[1].1, &down_centres([8.0, 6.0])));

    pointer_painted(&mut world, ON_DOWN, &["LeftButton"]);
    let centres = button_centres(&world);
    assert_eq!(centres[1].0, BUTTON_ACTIVE);
    assert!(
        all_close(&centres[1].1, &down_centres([6.0, 4.5])),
        "a pressed button is drawn 2 pixels narrower, as tall as its shape \
         keeps, got {:?}",
        centres[1].1
    );

    // Held down, it stays pressed off itself, and its bar stays hovered.
    pointer_painted(&mut world, OFF_BAR, &["LeftButton"]);
    assert_eq!(button_centres(&world)[1].0, BUTTON_ACTIVE);
    assert_eq!(painted_in(&world, STYLED_HOVER_TRACK).len(), 1);

    pointer_painted(&mut world, OFF_BAR, &[]);
    assert_eq!(button_centres(&world), vec![]);
}

#[test]
fn a_button_eases_its_colour_and_size() {
    let (mut world, _) = bar_canvas(EASED_BAR, HALF_ON_SCREEN);
    let demand = bar_clock(&mut world);
    bar_frame(&mut world, &demand, 0.1, ON_TRACK, &[]);
    bar_frame(&mut world, &demand, 0.4, ON_TRACK, &[]);

    bar_frame(&mut world, &demand, 0.1, ON_DOWN, &[]);
    assert_eq!(button_centres(&world).len(), 1, "both still at rest");
    assert!(bar_frame(&mut world, &demand, 0.075, ON_DOWN, &[]));
    let color = button_centres(&world)[1].0;
    assert!(
        color
            .iter()
            .zip([0.5, 0.5, 0.5, 1.0])
            .all(|(&actual, expected)| close_to(actual, expected)),
        "halfway through 150 ms, the colour is halfway, got {color:?}"
    );
    assert!(!bar_frame(&mut world, &demand, 0.1, ON_DOWN, &[]));
    assert_eq!(button_centres(&world)[1].0, BUTTON_HOVER);

    bar_frame(&mut world, &demand, 0.1, ON_DOWN, &["LeftButton"]);
    assert!(bar_frame(&mut world, &demand, 0.075, ON_DOWN, &["LeftButton"]));
    let width = 8.0 - 2.0 * ease_out(0.5);
    let centres = button_centres(&world);
    assert!(
        all_close(&centres[1].1, &down_centres([width, 6.0])),
        "halfway, the width has eased halfway and the height waits, got {:?}",
        centres[1].1
    );
    bar_frame(&mut world, &demand, 0.075, ON_DOWN, &["LeftButton"]);
    assert!(bar_frame(&mut world, &demand, 0.075, ON_DOWN, &["LeftButton"]));
    let height = 6.0 - 1.5 * ease_out(0.5);
    let centres = button_centres(&world);
    assert!(all_close(&centres[1].1, &down_centres([6.0, height])));
    assert!(!bar_frame(&mut world, &demand, 0.1, ON_DOWN, &["LeftButton"]));
    let centres = button_centres(&world);
    assert_eq!(centres[1].0, BUTTON_ACTIVE);
    assert!(all_close(&centres[1].1, &down_centres([6.0, 4.5])));
}

#[test]
fn a_click_on_a_button_moves_the_box_one_step_toward_its_end_and_no_further() {
    let (mut world, entity) = bar_canvas(EASED_BAR, HALF_ON_SCREEN);
    let click = |world: &mut World, at: [f32; 2]| {
        pointer_painted(world, at, &["LeftButton"]);
        pointer_painted(world, at, &[]);
    };

    pointer_painted(&mut world, ON_DOWN, &["LeftButton"]);
    pointer_painted(&mut world, ON_DOWN, &["LeftButton"]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 0.0],
        "a button held down moves nothing, however long it is held"
    );
    pointer_painted(&mut world, ON_DOWN, &[]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 10.0]);

    click(&mut world, ON_UP);
    click(&mut world, ON_UP);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 0.0],
        "a click toward an end the box is at moves it nowhere"
    );

    for _ in 0..6 {
        click(&mut world, ON_DOWN);
    }
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 50.0],
        "six steps down stop at the 50 pixels the box has"
    );

    pointer_painted(&mut world, ON_UP, &["LeftButton"]);
    pointer_painted(&mut world, OFF_BAR, &["LeftButton"]);
    pointer_painted(&mut world, OFF_BAR, &[]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 50.0],
        "a press let go of off its button is no click"
    );

    click(&mut world, ON_TRACK);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 50.0]);
}

#[test]
fn a_press_beside_the_thumb_moves_nothing_until_it_drags_at_the_thumbs_rate() {
    let (mut world, entity) = bar_canvas(EASED_BAR, HALF_ON_SCREEN);

    pointer_painted(&mut world, ON_TRACK, &["LeftButton"]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 0.0],
        "a press on the track moves nothing"
    );

    // 4 pixels down the bar at 50 pixels of box per 20 of thumb travel.
    pointer_painted(&mut world, [87.0, 37.0], &["LeftButton"]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 10.0]);

    // Off the bar the drag carries on, and the bar stays hovered.
    pointer_painted(&mut world, [40.0, 39.0], &["LeftButton"]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 15.0]);
    assert_eq!(painted_in(&world, STYLED_HOVER_TRACK).len(), 1);

    pointer_painted(&mut world, [40.0, 39.0], &[]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 15.0]);
    assert!(
        painted_in(&world, STYLED_HOVER_TRACK).is_empty(),
        "let go of off the bar, the bar rests"
    );
}

#[test]
fn content_that_changes_under_a_drag_moves_the_box_nothing() {
    let css = format!("{STYLED_BAR} scrollbar-track-press: drag;");
    let (mut world, entity) = bar_canvas(&css, HALF_ON_SCREEN);

    pointer_painted(&mut world, ON_TRACK, &["LeftButton"]);
    pointer_painted(&mut world, [87.0, 37.0], &["LeftButton"]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 10.0]);

    // The box now has 30 pixels to travel and a 25-pixel thumb.
    restyle(&mut world, entity, "content", "height", &px_value(80.0));
    let offset = offset_of(&world, entity, "#viewport")[1];
    pointer_painted(&mut world, [87.0, 38.0], &["LeftButton"]);
    assert_eq!(
        offset_of(&world, entity, "#viewport")[1],
        offset,
        "the first move after the content changed starts the drag again"
    );

    // 2 pixels at 30 pixels of box per 15 of thumb travel.
    pointer_painted(&mut world, [87.0, 40.0], &["LeftButton"]);
    assert_eq!(offset_of(&world, entity, "#viewport")[1], offset + 4.0);
}

#[test]
fn a_bar_that_writes_no_buttons_press_or_easing_is_the_bar_it_was() {
    let (mut world, entity) = bar_canvas(STYLED_BAR, HALF_ON_SCREEN);
    let demand = bar_clock(&mut world);
    bar_frame(&mut world, &demand, 0.1, OFF_BAR, &[]);

    assert!(!bar_frame(&mut world, &demand, 0.1, ON_TRACK, &[]));
    assert_eq!(
        demand.time_until_timed_frame(),
        None,
        "a bar that eases nothing asks for no frame"
    );
    assert_eq!(painted_in(&world, STYLED_THUMB), vec![([90.0, 5.0, 6.0, 20.0], 3.0)]);
    assert!(
        world.resource::<UiDrawList>().path_vertices.is_empty(),
        "and draws no buttons"
    );

    // Where the down button would be, a press pages.
    bar_frame(&mut world, &demand, 0.1, ON_DOWN, &["LeftButton"]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 30.0]);
}

#[test]
fn a_press_on_the_bar_of_a_menu_that_scrolls_leaves_it_open() {
    let rule = "#menu { position: absolute; left: 100px; top: 0; width: 60px; height: 20px; }";
    assert!(MODAL_DOC.contains(rule) && MODAL_DOC.contains(r#"<div id="menu"></div>"#));
    let doc = MODAL_DOC
        .replace(
            rule,
            "#menu { position: absolute; left: 100px; top: 0; width: 60px; height: 20px; \
             overflow-y: scroll; } #row { width: 60px; height: 60px; }",
        )
        .replace(
            r#"<div id="menu"></div>"#,
            r#"<div id="menu"><div id="row"></div></div>"#,
        );
    let (mut world, canvas) = navigation_world(&doc);
    let menu = raise(
        &mut world,
        canvas,
        "#menu",
        "#field",
        UiPopupBehavior::menu(),
    );

    // The menu opens at 0,80, and its bar runs down x 48..60.
    press_at(&mut world, [54.0, 90.0]);
    assert!(
        up(&world, canvas, menu),
        "a menu's bar is drawn by the menu, so a press on it is a press on the menu"
    );
    assert_eq!(closed(&world), Vec::new());
}

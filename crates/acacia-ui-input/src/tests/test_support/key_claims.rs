use super::*;
use acacia_ui_api::UIBindingId;
use acacia_ui_mount::UIBindingValue;

pub fn key_claims_are_reported_without_stopping_ui_navigation() {
    let (mut world, canvas) = navigation_world(PAGE);
    world.insert_resource(acacia_input::engine::input_new());
    let target = node_index(&world, canvas, "#target");
    with_canvas_mut(&mut world, canvas, |world, state| {
        acacia_ui_mount::try_presentation_focus(world, state, None, canvas, target).unwrap();
    });
    assert_eq!(report(&mut world), (true, Vec::new()));

    tap_key(&mut world, &[], "Tab");
    assert_eq!(focused(&world, canvas), Some(node_index(&world, canvas, "#right")));
}

fn report(world: &mut World) -> (bool, Vec<String>) {
    if world.get_resource::<acacia_input::Input>().is_none() {
        world.insert_resource(acacia_input::engine::input_new());
    }
    crate::publish_ui_context_claims(world);
    let input_res = world.resource::<acacia_input::Input>();
    let input = acacia_input::engine::InputState::of(&input_res);
    let name = format!("ui.focus.{}", PRIMARY_WINDOW_ID.value());
    input
        .primary()
        .context_stack
        .iter()
        .find(|ctx| acacia_input::engine::input_context_descriptor(ctx).name == name)
        .map_or((false, Vec::new()), |ctx| {
            (
                acacia_input::engine::input_context_claims_all_keys(ctx),
                acacia_input::engine::input_context_claimed_keys(ctx).to_vec(),
            )
        })
}

pub fn bound_key_claims_update_the_gameplay_report() {
    let html = PAGE.replace("acacia-key-claims=\"*\"", "acacia-bind-key-claims=\"claim\"");
    let (mut world, canvas) = navigation_world(&html);
    world.insert_resource(acacia_input::engine::input_new());
    let target = node_index(&world, canvas, "#target");
    for keys in ["*", "", "ArrowLeft", ""] {
        with_canvas_mut(&mut world, canvas, |world, state| {
            acacia_ui_mount::try_presentation_focus(world, state, None, canvas, target).unwrap();
            acacia_ui_mount::set_presentation_binding(
                world,
                state,
                UIBindingId::from_name("claim"),
                UIBindingValue::text(keys.to_owned()),
            )
            .unwrap();
        });
        let named = (keys == "ArrowLeft").then(|| keys.to_owned()).into_iter().collect();
        assert_eq!(report(&mut world), (keys == "*", named), "claim={keys:?}");
    }
}

pub(crate) const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; width: 200px; height: 100px; }
#scroll { width: 200px; height: 100px; overflow-y: scroll; }
button { position: absolute; width: 30px; height: 20px; }
#target { left: 60px; top: 40px; }
#left { left: 0; top: 40px; }
#right { left: 120px; top: 40px; }
#up { left: 60px; top: 0; }
#down { left: 60px; top: 80px; }
#content { height: 400px; }
</style></head><body><div id="scroll"><button id="left"></button><button id="target" acacia-key-claims="*" command="--activate"></button><button id="right"></button><button id="up"></button><button id="down"></button><div id="content"></div></div></body></html>"#;

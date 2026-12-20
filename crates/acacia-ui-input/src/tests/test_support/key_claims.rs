use super::*;
use acacia_ui_api::UIBindingId;
use acacia_ui_mount::UIBindingValue;

pub fn key_claims_are_reported_without_stopping_ui_navigation() {
    let (mut world, canvas) = navigation_world(PAGE);
    world.insert_resource(acacia_input::InputResource::new());
    let target = node_index(&world, canvas, "#target");
    let element = self::canvas(&world, canvas).identify(target);
    let store = world.resource_mut::<UIDocumentStore>();
    acacia_ui_mount::try_presentation_focus(store.get_mut(canvas).unwrap(), None, canvas, element).unwrap();
    assert_eq!(report(&mut world), (true, Vec::new()));

    tap_key(&mut world, &[], "Tab");
    assert_eq!(focused(&world, canvas), Some(node_index(&world, canvas, "#right")));
}

fn report(world: &mut World) -> (bool, Vec<String>) {
    if world.get_resource::<acacia_input::InputResource>().is_none() {
        world.insert_resource(acacia_input::InputResource::new());
    }
    crate::publish_ui_context_claims(world);
    let input = world.resource::<acacia_input::InputResource>();
    let name = format!("ui.focus.{}", PRIMARY_WINDOW_ID.0);
    input
        .primary()
        .context_stack
        .iter()
        .find(|ctx| ctx.descriptor.name == name)
        .map_or((false, Vec::new()), |ctx| {
            (ctx.claims_all_keys(), ctx.claimed_keys().to_vec())
        })
}

pub fn bound_key_claims_update_the_gameplay_report() {
    let html = PAGE.replace("acacia-key-claims=\"*\"", "acacia-bind-key-claims=\"claim\"");
    let (mut world, canvas) = navigation_world(&html);
    world.insert_resource(acacia_input::InputResource::new());
    let target = node_index(&world, canvas, "#target");
    for keys in ["*", "", "ArrowLeft", ""] {
        {
            let store = world.resource_mut::<UIDocumentStore>();
            let state = store.get_mut(canvas).unwrap();
            let element = state.identify(target);
            acacia_ui_mount::try_presentation_focus(state, None, canvas, element).unwrap();
            acacia_ui_mount::set_presentation_binding(
                state,
                UIBindingId::from_name("claim"),
                UIBindingValue::text(keys.to_owned()),
            )
            .unwrap();
        }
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

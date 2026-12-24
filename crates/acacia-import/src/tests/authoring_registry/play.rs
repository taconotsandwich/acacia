use acacia_node::NodeLoadPolicy;

use super::*;

/// The packages a project enables and the ones of them a game runs, as the
/// checks of both ask for them.
fn within<'a>(packages: &'a [&'a str]) -> impl Fn(&str) -> bool + 'a {
    move |package| packages.contains(&package)
}

#[test]
fn the_components_a_game_does_not_load_are_refused_only_without_their_package() {
    let authoring = with_server_only_layers(authoring_components());
    let component = |name| authoring.registry.get_by_name(name).unwrap();
    let left_out = |name| UnloadedComponent::left_out(component(name));
    let refused = |name| UnloadedComponent::refused(component(name), disabled_reason(PACKAGES_2D));
    let asked = |role, enabled: &[&str], runs: &[&str]| -> Vec<UnloadedComponent> {
        let named = ["RenderLayers", "Tags", "Zone2D"].map(|name| [left_out(name), refused(name)]);
        authoring
            .unloaded_components(role, within(enabled), within(runs))
            .into_iter()
            .filter(|component| named.iter().flatten().any(|named| named == component))
            .collect()
    };
    let core = ["acacia-core"];
    let both = ["acacia-core", "acacia-tilemap"];

    assert_eq!(asked(RuntimeRole::Server, &both, &both), []);
    assert_eq!(asked(RuntimeRole::Client, &both, &both), [left_out("RenderLayers")]);
    assert_eq!(asked(RuntimeRole::Server, &both, &core), [left_out("Zone2D")]);
    assert_eq!(asked(RuntimeRole::Server, &core, &core), [refused("Zone2D")]);
    assert_eq!(
        asked(RuntimeRole::Client, &core, &core),
        [left_out("RenderLayers"), refused("Zone2D")]
    );
}

/// A component of the other role whose package the project does not enable
/// fails a build of either role, so Play refuses it too.
#[test]
fn a_component_without_its_package_is_refused_whatever_its_role() {
    let mut authoring = with_server_only_layers(authoring_components());
    let layers = authoring.registry.get_by_name("RenderLayers").unwrap().descriptor.id;
    authoring.owners.insert(layers, &["acacia-tilemap"]);
    let layers = authoring.registry.get_by_name("RenderLayers").unwrap();
    let refused = UnloadedComponent::refused(layers, disabled_reason(&["acacia-tilemap"]));
    for role in ROLES {
        let unloaded = authoring.unloaded_components(role, within(&["acacia-core"]), within(&["acacia-core"]));
        assert!(unloaded.contains(&refused), "{role:?}: {unloaded:?}");
    }
}

/// Script and native-plugin components have no engine package a project could
/// disable.
#[test]
fn a_component_without_an_owner_is_loaded_whatever_packages_are_enabled() {
    let mut authoring = authoring_components();
    let layers = authoring.registry.get_by_name("RenderLayers").unwrap().descriptor.id;
    authoring.owners.remove(&layers);
    let layers = authoring.registry.get_by_name("RenderLayers").unwrap();
    let unloaded = authoring.unloaded_components(RuntimeRole::Server, |_| false, |_| false);
    assert!(!unloaded.contains(&UnloadedComponent::left_out(layers)));
    assert!(!unloaded.contains(&UnloadedComponent::refused(layers, disabled_reason(&["acacia-core"]))));
    assert_eq!(unloaded.len(), authoring.registry.descriptors().count() - 1);
}

/// What a game of `role` does not load, when it does not load `components`.
fn policy_of(role: RuntimeRole, components: Vec<UnloadedComponent>) -> NodeLoadPolicy {
    match role {
        RuntimeRole::Client => NodeLoadPolicy::for_client(components),
        RuntimeRole::Server => NodeLoadPolicy::for_server(components),
    }
}

#[test]
fn play_keeps_of_a_world_what_a_build_of_its_role_keeps() {
    let authoring = with_server_only_layers(authoring_components());
    let file = world_of_both_roles(&authoring);
    let enabled = ["acacia-core", "acacia-tilemap"];
    for role in ROLES {
        for runs in [&enabled[..1], &enabled[..]] {
            let mut built = file.clone();
            let removed = authoring.filter_for_role(&mut built, role, within(runs)).unwrap();
            assert_ne!(removed, NOTHING);

            let unloaded = authoring.unloaded_components(role, within(&enabled), within(runs));
            let mut played = file.clone();
            let left_out = policy_of(role, unloaded)
                .apply(&mut played, authoring.registry())
                .unwrap();

            assert_eq!(played, built, "{role:?} {runs:?}");
            let outside = authoring.outside_role(&file, role, within(runs));
            assert_eq!(left_out.len(), outside.nodes.len());
        }
    }
}

#[test]
fn play_refuses_a_disabled_package_in_the_words_of_a_build() {
    let authoring = authoring_components();
    let file = world_of_both_roles(&authoring);
    let core = ["acacia-core"];
    let issues = authoring.validate_enabled_packages(&file, within(&core));
    assert_eq!(issues.len(), 4, "{issues:?}");
    for role in ROLES {
        let policy = policy_of(role, authoring.unloaded_components(role, within(&core), within(&core)));
        assert_eq!(policy.remove_components(&mut file.clone()), issues);
        let error = policy.apply(&mut file.clone(), authoring.registry()).unwrap_err();
        assert_eq!(error.to_string(), issues.join("; "));
    }
}

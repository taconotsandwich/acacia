use super::*;
use crate::agent_type::NavAgentTypeId;
use crate::area::NavAreaId;

#[test]
fn install_navigation_runtime_installs_the_shared_resources_once() {
    let mut app = App::new();
    install_navigation_runtime(&mut app);
    app.world
        .resource_mut::<NavAreaCosts>()
        .set(NavAgentTypeId::new(0), NavAreaId::new(3).unwrap(), 2.0)
        .unwrap();

    install_navigation_runtime(&mut app);

    assert_eq!(
        app.world
            .resource::<NavAreaCosts>()
            .get(NavAgentTypeId::new(0), NavAreaId::new(3).unwrap()),
        2.0
    );
    assert!(app.world.get_resource::<NavigationSettings>().is_some());
    assert!(app.world.get_resource::<NavDebugConfig>().is_some());
    assert!(app.world.get_resource::<NavDebugDrawBuffer>().is_some());
}

use acacia_ecs::world::World;

use super::*;

struct Session {
    world: World,
}

fn session_world(session: &mut Session) -> &mut World {
    &mut session.world
}

fn install_session() -> InstalledWorld<Session> {
    InstalledWorld::install(
        Box::new(Session {
            world: World::new(),
        }),
        session_world,
    )
    .unwrap_or_else(|_| panic!("no world is bound"))
}

#[test]
fn installed_world_stays_bound_between_host_calls() {
    let mut installed = install_session();

    assert_eq!(with_world_mut(|world| world.spawn()).map(|_| ()), Some(()));
    let alive = installed.with_owner(|session| session.world.alive_count());
    assert_eq!(alive, Some(1));
    assert_eq!(with_world(|world| world.alive_count()), Some(1));

    assert!(installed.try_uninstall());
    assert!(with_world(|_| ()).is_none());
    assert_eq!(
        installed.owner().map(|session| session.world.alive_count()),
        Some(1)
    );
}

#[test]
fn installed_world_blocks_other_bindings() {
    let mut installed = install_session();
    let mut other = World::new();

    assert!(enter_world(&mut other, |_| ()).is_none());
    assert!(
        InstalledWorld::install(
            Box::new(Session {
                world: World::new()
            }),
            session_world
        )
        .is_err()
    );
    assert!(installed.owner().is_none());
    assert!(installed.try_uninstall());
}

#[test]
fn installed_world_refuses_uninstall_and_host_lends_while_borrowed() {
    let mut installed = install_session();

    let refused = with_world(|_| installed.try_uninstall());
    assert_eq!(refused, Some(false));
    let host = with_world_mut(|_| installed.with_owner(|_| ()).is_none());
    assert_eq!(host, Some(true));

    let during_lend = installed.with_owner(|session| {
        (
            with_world(|_| ()).is_none(),
            cross_world(&mut session.world, || {
                with_world_mut(|world| world.spawn()).is_some()
            }),
        )
    });

    assert_eq!(during_lend, Some((true, true)));
    assert!(installed.try_uninstall());
    assert!(!installed.is_installed());
}

#[test]
fn owned_world_uninstall_refuses_a_foreign_handle() {
    let handle = install_owned_world(Box::new(World::new())).expect("no world is bound");

    assert!(install_owned_world(Box::new(World::new())).is_none());
    assert!(!uninstall_owned_world(0));
    assert!(!uninstall_owned_world(handle ^ 0x10));
    assert_eq!(with_world(|world| world.alive_count()), Some(0));
    assert!(!with_world(|_| uninstall_owned_world(handle)).expect("world is bound"));

    assert!(uninstall_owned_world(handle));
    assert!(with_world(|_| ()).is_none());
    assert!(!uninstall_owned_world(handle));
}

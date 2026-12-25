//! A script the C# side has no factory for waits with its record, and attaches
//! at the reload that brings the factory.

use acacia_ecs::World;
use acacia_script_fields::PendingScriptFields;

use super::refused_teardown::{
    AUTHORED, DISABLED, ENABLED, WITHOUT_FACTORY, author_scripts, handle, load_assembly, start_play, stored,
};
use super::session::reset_generation_test_callbacks;
use crate::managed_scripts::play::reload::{detach_managed_scripts_for_reload, stage_managed_scripts_for_reload};
use crate::managed_scripts::play::teardown_managed_play;
use crate::managed_scripts::test_support::enter_managed_play_test;
use crate::pending_scripts::{ManagedScriptAttachReport, attach_pending_managed_scripts_report};

/// Detaches the live scripts and attaches what waits to an assembly that has a
/// factory for each of `factories`, as a reload does.
fn reload(world: &mut World, factories: &[&'static str]) -> ManagedScriptAttachReport {
    let staged = stage_managed_scripts_for_reload(world).expect("the reload stages its scripts");
    detach_managed_scripts_for_reload(world, &staged).expect("the reload detaches its scripts");
    load_assembly(world, factories);
    attach_pending_managed_scripts_report(world)
}

#[test]
fn a_waiting_script_attaches_at_the_reload_that_brings_its_factory() {
    let _managed_play_guard = enter_managed_play_test();
    reset_generation_test_callbacks();
    let mut world = World::new();
    let entity = author_scripts(&mut world, AUTHORED.len());
    let authored = world.get_component::<PendingScriptFields>(entity).unwrap().clone();
    start_play(&mut world, &[ENABLED, DISABLED]);

    let start = attach_pending_managed_scripts_report(&mut world);
    assert_eq!((start.attached, start.failed), (2, 0), "{:?}", start.failed_details);
    let same_assembly = reload(&mut world, &[ENABLED, DISABLED]);
    assert_eq!(
        (same_assembly.attached, same_assembly.failed),
        (2, 0),
        "{:?}",
        same_assembly.failed_details
    );

    {
        let waiting = world.get_component::<PendingScriptFields>(entity).unwrap();
        assert_eq!(waiting.scripts.keys().collect::<Vec<_>>(), [WITHOUT_FACTORY]);
        assert_eq!(waiting.scripts[WITHOUT_FACTORY], authored.scripts[WITHOUT_FACTORY]);
        assert_eq!(waiting.is_enabled(WITHOUT_FACTORY), Some(false));
    }

    let new_assembly = reload(&mut world, &[ENABLED, DISABLED, WITHOUT_FACTORY]);

    assert_eq!(
        (new_assembly.attached, new_assembly.failed),
        (3, 0),
        "{:?}",
        new_assembly.failed_details
    );
    for (script, speed, enabled) in AUTHORED {
        assert!(
            handle(&world, entity, script).is_some_and(|handle| handle != 0),
            "{script} is live"
        );
        assert_eq!(stored(&world, entity, script), (speed, enabled), "{script}");
    }
    assert!(world.get_component::<PendingScriptFields>(entity).is_none());
    teardown_managed_play(&mut world).expect("play ends");
}

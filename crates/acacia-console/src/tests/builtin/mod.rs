use super::*;
use acacia_ecs::World;

#[test]
fn help_command_lists_builtins() {
    let mut reg = CommandRegistry::new();
    register_builtin_commands(&mut reg);

    let result = reg.execute("help");
    match result {
        CommandResult::Ok(Some(text)) => {
            assert!(text.contains("help"));
            assert!(text.contains("clear"));
            assert!(text.contains("set"));
            assert!(text.contains("get"));
            assert!(text.contains("find"));
            assert!(text.contains("spawn-empty"));
            assert!(text.contains("destroy"));
        }
        _ => panic!("expected Ok with help text"),
    }
}

#[test]
fn clear_command_returns_marker() {
    let mut reg = CommandRegistry::new();
    register_builtin_commands(&mut reg);

    let result = reg.execute("clear");
    assert!(matches!(result, CommandResult::Ok(Some(ref msg)) if msg == "[clear]"));
}

#[test]
fn find_without_world_returns_error() {
    let mut reg = CommandRegistry::new();
    register_builtin_commands(&mut reg);

    let result = reg.execute("find test");
    assert!(matches!(result, CommandResult::Error(ref msg) if msg.contains("requires engine context")));
}

#[test]
fn find_with_world() {
    let mut reg = CommandRegistry::new();
    register_builtin_commands(&mut reg);

    let mut world = World::new();
    world.spawn();

    let result = reg.execute_with_world("find Entity", Some(&mut world));
    assert!(matches!(result, CommandResult::Ok(Some(_))));
}

#[test]
fn stats_with_world() {
    let mut reg = CommandRegistry::new();
    register_builtin_commands(&mut reg);

    let mut world = World::new();
    world.spawn();

    let result = reg.execute_with_world("stats", Some(&mut world));
    match result {
        CommandResult::Ok(Some(text)) => {
            assert!(text.contains("Entities:"));
            assert!(text.contains("Archetypes:"));
        }
        _ => panic!("expected Ok with stats text"),
    }
}

#[test]
fn spawn_creates_entities() {
    let mut reg = CommandRegistry::new();
    register_builtin_commands(&mut reg);

    let mut world = World::new();
    let before = world.alive_count();

    let result = reg.execute_with_world("spawn-empty 3", Some(&mut world));
    assert!(matches!(result, CommandResult::Ok(Some(ref msg)) if msg.contains("Spawned 3 empty")));
    assert_eq!(world.alive_count(), before + 3);
}

#[test]
fn destroy_removes_entity() {
    let mut reg = CommandRegistry::new();
    register_builtin_commands(&mut reg);

    let mut world = World::new();
    let entity = world.spawn();
    let idx = entity.index();

    let result = reg.execute_with_world(&format!("destroy {idx}"), Some(&mut world));
    assert!(matches!(result, CommandResult::Ok(Some(ref msg)) if msg.contains("Destroyed")));
}

#[test]
fn time_scale_var_exists() {
    let mut reg = CommandRegistry::new();
    register_builtin_commands(&mut reg);

    assert_eq!(reg.get_var("time.scale"), Some(&ConsoleVarType::Float(1.0)));
}

#[test]
fn set_time_scale() {
    let mut reg = CommandRegistry::new();
    register_builtin_commands(&mut reg);

    let result = reg.execute("set time.scale 0.5");
    assert!(matches!(result, CommandResult::Ok(Some(ref msg)) if msg.contains("0.5")));
    assert_eq!(reg.get_var("time.scale"), Some(&ConsoleVarType::Float(0.5)));
}

#[test]
fn profiler_overlay_command_and_var_are_removed() {
    let mut reg = CommandRegistry::new();
    register_builtin_commands(&mut reg);

    assert_eq!(reg.get_var("profiler.overlay"), None);
    let result = reg.execute("profiler.overlay");
    assert!(matches!(result, CommandResult::Error(_)));
    if let CommandResult::Ok(Some(text)) = reg.execute("help") {
        assert!(!text.contains("profiler.overlay"));
    }
}

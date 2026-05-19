use crate::command::{CommandRegistry, CommandResult, ConsoleVarType};

/// Register all built-in console commands.
pub fn register_builtin_commands(registry: &mut CommandRegistry) {
    register_help(registry);
    register_clear(registry);
    register_find(registry);
    register_echo(registry);
    register_stats(registry);
    register_quit(registry);
    register_inspect(registry);
    register_spawn(registry);
    register_destroy(registry);
    register_exec(registry);
    register_profiler_overlay(registry);
    register_render_wireframe(registry);
    register_physics_debug(registry);

    // Register default console variables.
    registry.register_var(
        "time.scale",
        "Time scale multiplier",
        ConsoleVarType::Float(1.0),
    );
    registry.register_var(
        "render.wireframe",
        "Enable wireframe rendering",
        ConsoleVarType::Bool(false),
    );
    registry.register_var(
        "physics.debug",
        "Enable physics debug visualization",
        ConsoleVarType::Bool(false),
    );
    registry.register_var(
        "profiler.overlay",
        "Show profiler overlay",
        ConsoleVarType::Bool(false),
    );
}

fn register_help(registry: &mut CommandRegistry) {
    registry.register(
        "help",
        "List all commands or show help for a specific command",
        |args| {
            if args.is_empty() {
                let help_text = [
                    "Built-in commands:",
                    "  help [command]         - Show this help",
                    "  clear                  - Clear the console",
                    "  echo <text>            - Print text to console",
                    "  stats                  - Show engine statistics",
                    "  set <key> <value>      - Set a console variable",
                    "  get <key>              - Get a console variable",
                    "  find <pattern>         - Find entities by name",
                    "  inspect <entity>       - Print entity components",
                    "  spawn-empty [count]    - Spawn empty entities",
                    "  destroy <entity>       - Destroy an entity",
                    "  exec <file>            - Execute commands from a file",
                    "  quit                   - Quit the application",
                    "  profiler.overlay       - Toggle profiler overlay",
                    "  render.wireframe       - Toggle wireframe mode",
                    "  physics.debug          - Toggle physics debug vis",
                    "  time.scale <float>     - Set time scale (alias for 'set time.scale')",
                ];
                CommandResult::Ok(Some(help_text.join("\n")))
            } else {
                CommandResult::Ok(Some(format!(
                    "No detailed help available for '{}'",
                    args[0]
                )))
            }
        },
    );
}

fn register_clear(registry: &mut CommandRegistry) {
    registry.register("clear", "Clear the console", |_args| {
        CommandResult::Ok(Some("[clear]".to_string()))
    });
}

fn register_find(registry: &mut CommandRegistry) {
    registry.register_world_command("find", "Find entities by name pattern", |args, world| {
        if args.is_empty() {
            return CommandResult::Error("usage: find <pattern>".to_string());
        }
        let pattern = args[0].to_lowercase();
        let mut matches = Vec::new();

        for entity in world.all_entities() {
            let label = format!("Entity#{}", entity.index());
            if label.to_lowercase().contains(&pattern) || pattern == "*" {
                matches.push(format!("  {} (gen={})", label, entity.generation()));
            }
        }

        if matches.is_empty() {
            CommandResult::Ok(Some(format!("No entities matching '{}'", args[0])))
        } else {
            let header = format!("Found {} entities:", matches.len());
            matches.insert(0, header);
            CommandResult::Ok(Some(matches.join("\n")))
        }
    });
}

fn register_echo(registry: &mut CommandRegistry) {
    registry.register("echo", "Print text to the console", |args| {
        CommandResult::Ok(Some(args.join(" ")))
    });
}

fn register_stats(registry: &mut CommandRegistry) {
    registry.register_world_command("stats", "Show engine statistics", |_args, world| {
        let entity_count = world.alive_count();
        let archetype_count = world.archetypes().len();
        CommandResult::Ok(Some(format!(
            "Entities: {entity_count}\nArchetypes: {archetype_count}"
        )))
    });
}

fn register_quit(registry: &mut CommandRegistry) {
    registry.register("quit", "Quit the application", |_args| {
        CommandResult::Ok(Some("[quit]".to_string()))
    });
}

fn register_inspect(registry: &mut CommandRegistry) {
    registry.register_world_command("inspect", "Print entity's components", |args, world| {
        if args.is_empty() {
            return CommandResult::Error("usage: inspect <entity_index>".to_string());
        }
        let index: u32 = match args[0].parse() {
            Ok(i) => i,
            Err(_) => return CommandResult::Error(format!("invalid entity index: '{}'", args[0])),
        };

        // Find the entity by scanning alive entities for the matching index.
        let entity = match world.all_entities().find(|e| e.index() == index) {
            Some(e) => e,
            None => return CommandResult::Error(format!("no living entity with index {index}")),
        };

        // Collect component names by testing each registered type.
        let mut names: Vec<&str> = Vec::new();
        for info in world.component_registry().iter() {
            if world.has_component_by_id(entity, info.type_id) {
                names.push(info.name);
            }
        }

        if names.is_empty() {
            CommandResult::Ok(Some(format!("Entity {index}: (no components)")))
        } else {
            let mut lines = vec![format!("Entity {index}:")];
            for name in &names {
                lines.push(format!("  - {name}"));
            }
            CommandResult::Ok(Some(lines.join("\n")))
        }
    });
}

fn register_spawn(registry: &mut CommandRegistry) {
    registry.register_world_command("spawn-empty", "Spawn empty entities", |args, world| {
        let count: u32 = if args.is_empty() {
            1
        } else {
            args[0].parse().unwrap_or(1)
        };

        let mut spawned = Vec::new();
        for _ in 0..count {
            let entity = world.spawn();
            spawned.push(entity.index());
        }

        CommandResult::Ok(Some(format!(
            "Spawned {count} empty entity(s): {:?}",
            spawned
        )))
    });
}

fn register_destroy(registry: &mut CommandRegistry) {
    registry.register_world_command("destroy", "Destroy an entity by index", |args, world| {
        if args.is_empty() {
            return CommandResult::Error("usage: destroy <entity_index>".to_string());
        }
        let index: u32 = match args[0].parse() {
            Ok(i) => i,
            Err(_) => return CommandResult::Error(format!("invalid entity index: '{}'", args[0])),
        };

        let entity = match world.all_entities().find(|e| e.index() == index) {
            Some(e) => e,
            None => return CommandResult::Error(format!("no living entity with index {index}")),
        };

        if world.despawn(entity) {
            CommandResult::Ok(Some(format!("Destroyed entity {index}")))
        } else {
            CommandResult::Error(format!("failed to destroy entity {index}"))
        }
    });
}

fn register_exec(registry: &mut CommandRegistry) {
    registry.register("exec", "Execute commands from a file", |args| {
        if args.is_empty() {
            return CommandResult::Error("usage: exec <file_path>".to_string());
        }
        // File execution is handled by the caller, which
        // reads the file and executes each line via execute_with_world.
        CommandResult::Ok(Some(format!("[exec:{}]", args[0])))
    });
}

fn register_profiler_overlay(registry: &mut CommandRegistry) {
    registry.register("profiler.overlay", "Toggle profiler overlay", |_args| {
        CommandResult::Ok(Some("[toggle:profiler.overlay]".to_string()))
    });
}

fn register_render_wireframe(registry: &mut CommandRegistry) {
    registry.register("render.wireframe", "Toggle wireframe rendering", |_args| {
        CommandResult::Ok(Some("[toggle:render.wireframe]".to_string()))
    });
}

fn register_physics_debug(registry: &mut CommandRegistry) {
    registry.register(
        "physics.debug",
        "Toggle physics debug visualization",
        |_args| CommandResult::Ok(Some("[toggle:physics.debug]".to_string())),
    );
}

#[cfg(test)]
mod tests {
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
        assert!(
            matches!(result, CommandResult::Error(ref msg) if msg.contains("requires engine context"))
        );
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
        assert!(
            matches!(result, CommandResult::Ok(Some(ref msg)) if msg.contains("Spawned 3 empty"))
        );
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
}

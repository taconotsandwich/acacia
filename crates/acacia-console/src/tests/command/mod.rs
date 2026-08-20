use super::*;

#[test]
fn execute_unknown_command() {
    let mut reg = CommandRegistry::new();
    let result = reg.execute("nonexistent");
    assert!(matches!(result, CommandResult::Error(ref msg) if msg.contains("unknown command")));
}

#[test]
fn execute_registered_command() {
    let mut reg = CommandRegistry::new();
    reg.register("ping", "Pong!", |_args| {
        CommandResult::Ok(Some("pong".to_string()))
    });

    let result = reg.execute("ping");
    assert!(matches!(result, CommandResult::Ok(Some(ref msg)) if msg == "pong"));
}

#[test]
fn command_receives_args() {
    let mut reg = CommandRegistry::new();
    reg.register("echo", "Echo args", |args| {
        CommandResult::Ok(Some(args.join(" ")))
    });

    let result = reg.execute("echo hello world");
    assert!(matches!(result, CommandResult::Ok(Some(ref msg)) if msg == "hello world"));
}

#[test]
fn set_get_roundtrip_float() {
    let mut reg = CommandRegistry::new();
    reg.register_var("time.scale", "Time scale", ConsoleVarType::Float(1.0));

    reg.execute("set time.scale 0.5");
    assert_eq!(reg.get_var("time.scale"), Some(&ConsoleVarType::Float(0.5)));

    let result = reg.execute("get time.scale");
    assert!(matches!(result, CommandResult::Ok(Some(ref msg)) if msg.contains("0.5")));
}

#[test]
fn set_get_roundtrip_bool() {
    let mut reg = CommandRegistry::new();
    reg.register_var("render.vsync", "VSync", ConsoleVarType::Bool(true));

    reg.execute("set render.vsync false");
    assert_eq!(
        reg.get_var("render.vsync"),
        Some(&ConsoleVarType::Bool(false))
    );
}

#[test]
fn set_get_roundtrip_int() {
    let mut reg = CommandRegistry::new();
    reg.register_var("max_fps", "Max FPS", ConsoleVarType::Int(60));

    reg.execute("set max_fps 120");
    assert_eq!(reg.get_var("max_fps"), Some(&ConsoleVarType::Int(120)));
}

#[test]
fn set_type_mismatch() {
    let mut reg = CommandRegistry::new();
    reg.register_var("flag", "A flag", ConsoleVarType::Bool(false));

    let result = reg.execute("set flag hello");
    assert!(matches!(result, CommandResult::Error(ref msg) if msg.contains("cannot parse")));
}

#[test]
fn set_wrong_arity() {
    let mut reg = CommandRegistry::new();
    let result = reg.execute("set");
    assert!(matches!(result, CommandResult::Error(ref msg) if msg.contains("usage")));
}

#[test]
fn get_unknown_var() {
    let mut reg = CommandRegistry::new();
    let result = reg.execute("get nonexistent");
    assert!(
        matches!(result, CommandResult::Error(ref msg) if msg.contains("unknown variable"))
    );
}

#[test]
fn completions_empty_prefix() {
    let mut reg = CommandRegistry::new();
    reg.register("help", "Help", |_| CommandResult::Ok(None));
    reg.register("clear", "Clear", |_| CommandResult::Ok(None));

    let completions = reg.completions("");
    assert!(completions.contains(&"help".to_string()));
    assert!(completions.contains(&"clear".to_string()));
    assert!(completions.contains(&"set".to_string()));
    assert!(completions.contains(&"get".to_string()));
}

#[test]
fn completions_partial_command() {
    let mut reg = CommandRegistry::new();
    reg.register("help", "Help", |_| CommandResult::Ok(None));
    reg.register("history", "History", |_| CommandResult::Ok(None));
    reg.register("clear", "Clear", |_| CommandResult::Ok(None));

    let completions = reg.completions("h");
    assert!(completions.contains(&"help".to_string()));
    assert!(completions.contains(&"history".to_string()));
    assert!(!completions.contains(&"clear".to_string()));
}

#[test]
fn completions_var_name() {
    let mut reg = CommandRegistry::new();
    reg.register_var("render.vsync", "VSync", ConsoleVarType::Bool(true));
    reg.register_var("render.fov", "FOV", ConsoleVarType::Float(90.0));
    reg.register_var("audio.volume", "Volume", ConsoleVarType::Float(1.0));

    let completions = reg.completions("set render");
    assert_eq!(completions.len(), 2);
    assert!(completions.contains(&"render.vsync".to_string()));
    assert!(completions.contains(&"render.fov".to_string()));
}

#[test]
fn command_panic_caught_and_registry_remains_usable() {
    let mut reg = CommandRegistry::new();
    reg.register("boom", "Explode", |_| {
        panic!("kaboom");
    });
    reg.register("ping", "Pong!", |_| {
        CommandResult::Ok(Some("pong".to_string()))
    });

    let result = reg.execute("boom");
    assert!(
        matches!(result, CommandResult::Error(ref msg) if msg == "command 'boom' panicked")
    );

    let result = reg.execute("ping");
    assert!(matches!(result, CommandResult::Ok(Some(ref msg)) if msg == "pong"));
}

#[test]
fn empty_input_no_op() {
    let mut reg = CommandRegistry::new();
    let result = reg.execute("");
    assert!(matches!(result, CommandResult::Ok(None)));
}

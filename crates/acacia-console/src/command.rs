use std::{collections::HashMap, sync::Arc};

use acacia_ecs::World;

use crate::parser::parse_command;

/// Result of executing a console command.
#[derive(Debug, Clone)]
pub enum CommandResult {
    Ok(Option<String>),
    Error(String),
}

/// Type alias for a boxed command handler function.
pub type CommandHandlerFn = Box<dyn Fn(&[&str]) -> CommandResult + Send + Sync>;

/// Type alias for a command handler that requires World access.
pub type WorldCommandHandlerFn = Box<dyn Fn(&[&str], &mut World) -> CommandResult + Send + Sync>;

/// Handler for a console command.
pub enum CommandHandler {
    Rust(CommandHandlerFn),
    World(WorldCommandHandlerFn),
}

/// A registered console command.
pub struct RegisteredCommand {
    pub name: String,
    pub description: String,
    pub handler: CommandHandler,
}

/// Console variable type for `set`/`get` commands.
#[derive(Debug, Clone, PartialEq)]
pub enum ConsoleVarType {
    Bool(bool),
    Float(f64),
    Int(i64),
    String(String),
}

impl std::fmt::Display for ConsoleVarType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConsoleVarType::Bool(v) => write!(f, "{v}"),
            ConsoleVarType::Float(v) => write!(f, "{v}"),
            ConsoleVarType::Int(v) => write!(f, "{v}"),
            ConsoleVarType::String(v) => write!(f, "{v}"),
        }
    }
}

/// Type alias for a console variable getter closure.
pub type ConsoleVarGetter = Box<dyn Fn(&World) -> ConsoleVarType + Send + Sync>;

/// Type alias for a console variable setter closure.
pub type ConsoleVarSetter = Box<dyn Fn(&mut World, &ConsoleVarType) + Send + Sync>;

/// A console variable: typed, with optional getter/setter closures for live
/// engine state access.
pub struct ConsoleVar {
    pub name: String,
    pub description: String,
    pub default_value: ConsoleVarType,
    pub current_value: ConsoleVarType,
    /// Optional closure to read the live value from the World.
    pub getter: Option<ConsoleVarGetter>,
    /// Optional closure to write the value to the World.
    pub setter: Option<ConsoleVarSetter>,
}

/// Registry of all console commands and variables.
pub struct CommandRegistry {
    commands: HashMap<String, Arc<RegisteredCommand>>,
    variables: HashMap<String, ConsoleVar>,
}

impl CommandRegistry {
    pub fn new() -> Self {
        Self {
            commands: HashMap::new(),
            variables: HashMap::new(),
        }
    }

    /// Register a command.
    pub fn register(
        &mut self,
        name: impl Into<String>,
        description: impl Into<String>,
        handler: impl Fn(&[&str]) -> CommandResult + Send + Sync + 'static,
    ) {
        let name = name.into();
        self.commands.insert(
            name.clone(),
            Arc::new(RegisteredCommand {
                name: name.clone(),
                description: description.into(),
                handler: CommandHandler::Rust(Box::new(handler)),
            }),
        );
    }

    /// Register a command that requires `&mut World` access.
    pub fn register_world_command(
        &mut self,
        name: impl Into<String>,
        description: impl Into<String>,
        handler: impl Fn(&[&str], &mut World) -> CommandResult + Send + Sync + 'static,
    ) {
        let name = name.into();
        self.commands.insert(
            name.clone(),
            Arc::new(RegisteredCommand {
                name: name.clone(),
                description: description.into(),
                handler: CommandHandler::World(Box::new(handler)),
            }),
        );
    }

    /// Register a console variable.
    pub fn register_var(
        &mut self,
        name: impl Into<String>,
        description: impl Into<String>,
        default_value: ConsoleVarType,
    ) {
        let name = name.into();
        self.variables.insert(
            name.clone(),
            ConsoleVar {
                name: name.clone(),
                description: description.into(),
                current_value: default_value.clone(),
                default_value,
                getter: None,
                setter: None,
            },
        );
    }

    /// Register a console variable with getter/setter closures for live World access.
    pub fn register_var_with_accessors(
        &mut self,
        name: impl Into<String>,
        description: impl Into<String>,
        default_value: ConsoleVarType,
        getter: impl Fn(&World) -> ConsoleVarType + Send + Sync + 'static,
        setter: impl Fn(&mut World, &ConsoleVarType) + Send + Sync + 'static,
    ) {
        let name = name.into();
        self.variables.insert(
            name.clone(),
            ConsoleVar {
                name: name.clone(),
                description: description.into(),
                current_value: default_value.clone(),
                default_value,
                getter: Some(Box::new(getter)),
                setter: Some(Box::new(setter)),
            },
        );
    }

    /// Execute a command string without World access. Convenience wrapper.
    pub fn execute(&mut self, input: &str) -> CommandResult {
        self.execute_with_world(input, None)
    }

    /// Execute a command string. If `world` is `Some`, World-requiring
    /// commands and variable accessors can operate; otherwise they return
    /// an error.
    pub fn execute_with_world(&mut self, input: &str, world: Option<&mut World>) -> CommandResult {
        let tokens = parse_command(input);
        if tokens.is_empty() {
            return CommandResult::Ok(None);
        }

        let name = &tokens[0];
        let args: Vec<&str> = tokens[1..].iter().map(|s| s.as_str()).collect();

        // Check for built-in variable commands first.
        if name == "set" {
            return self.execute_set(&args, world);
        }
        if name == "get" {
            return self.execute_get(&args, world);
        }

        match self.commands.get(name.as_str()).cloned() {
            Some(cmd) => {
                let result =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &cmd.handler {
                        CommandHandler::Rust(f) => f(&args),
                        CommandHandler::World(f) => match world {
                            Some(w) => f(&args, w),
                            None => CommandResult::Error(format!(
                                "command '{name}' requires engine context"
                            )),
                        },
                    }));
                match result {
                    Ok(r) => r,
                    Err(_) => CommandResult::Error(format!("command '{name}' panicked")),
                }
            }
            None => CommandResult::Error(format!("unknown command: {name}")),
        }
    }

    fn execute_set(&mut self, args: &[&str], world: Option<&mut World>) -> CommandResult {
        if args.len() != 2 {
            return CommandResult::Error("usage: set <key> <value>".to_string());
        }
        let key = args[0];
        let value_str = args[1];

        let var = match self.variables.get_mut(key) {
            Some(v) => v,
            None => return CommandResult::Error(format!("unknown variable: {key}")),
        };

        let parsed = match &var.current_value {
            ConsoleVarType::Bool(_) => match value_str {
                "true" | "1" => Some(ConsoleVarType::Bool(true)),
                "false" | "0" => Some(ConsoleVarType::Bool(false)),
                _ => None,
            },
            ConsoleVarType::Float(_) => value_str.parse::<f64>().ok().map(ConsoleVarType::Float),
            ConsoleVarType::Int(_) => value_str.parse::<i64>().ok().map(ConsoleVarType::Int),
            ConsoleVarType::String(_) => Some(ConsoleVarType::String(value_str.to_string())),
        };

        match parsed {
            Some(val) => {
                var.current_value = val.clone();
                // Invoke the setter closure if available and World is provided.
                if let Some(setter) = &var.setter {
                    if let Some(w) = world {
                        setter(w, &val);
                    }
                }
                CommandResult::Ok(Some(format!("{key} = {}", var.current_value)))
            }
            None => CommandResult::Error(format!(
                "cannot parse '{value_str}' as {}",
                type_name(&var.current_value)
            )),
        }
    }

    fn execute_get(&self, args: &[&str], world: Option<&mut World>) -> CommandResult {
        if args.len() != 1 {
            return CommandResult::Error("usage: get <key>".to_string());
        }
        let key = args[0];
        match self.variables.get(key) {
            Some(var) => {
                // Use the getter closure if available and World is provided.
                let value = if let (Some(getter), Some(w)) = (&var.getter, world) {
                    getter(w)
                } else {
                    var.current_value.clone()
                };
                CommandResult::Ok(Some(format!("{key} = {value}")))
            }
            None => CommandResult::Error(format!("unknown variable: {key}")),
        }
    }

    /// Get completions for a partial input.
    pub fn completions(&self, partial: &str) -> Vec<String> {
        let tokens = parse_command(partial);
        if tokens.is_empty() {
            // List all command names.
            let mut names: Vec<String> = self.commands.keys().cloned().collect();
            names.extend(["set".to_string(), "get".to_string()]);
            names.sort();
            return names;
        }

        if tokens.len() == 1 {
            // Complete command name.
            let prefix = &tokens[0];
            let mut matches: Vec<String> = self
                .commands
                .keys()
                .filter(|k| k.starts_with(prefix.as_str()))
                .cloned()
                .collect();
            if "set".starts_with(prefix.as_str()) {
                matches.push("set".to_string());
            }
            if "get".starts_with(prefix.as_str()) {
                matches.push("get".to_string());
            }
            matches.sort();
            matches.dedup();
            return matches;
        }

        // For set/get, complete variable names.
        if (tokens[0] == "set" || tokens[0] == "get") && tokens.len() == 2 {
            let prefix = &tokens[1];
            let mut matches: Vec<String> = self
                .variables
                .keys()
                .filter(|k| k.starts_with(prefix.as_str()))
                .cloned()
                .collect();
            matches.sort();
            return matches;
        }

        Vec::new()
    }

    /// List all registered commands (name, description).
    pub fn list_commands(&self) -> Vec<(&str, &str)> {
        let mut cmds: Vec<(&str, &str)> = self
            .commands
            .values()
            .map(|c| (c.name.as_str(), c.description.as_str()))
            .collect();
        cmds.sort_by_key(|(name, _)| *name);
        cmds
    }

    /// Get a variable's current value.
    pub fn get_var(&self, name: &str) -> Option<&ConsoleVarType> {
        self.variables.get(name).map(|v| &v.current_value)
    }
}

impl Default for CommandRegistry {
    fn default() -> Self {
        Self::new()
    }
}

fn type_name(val: &ConsoleVarType) -> &'static str {
    match val {
        ConsoleVarType::Bool(_) => "bool",
        ConsoleVarType::Float(_) => "float",
        ConsoleVarType::Int(_) => "int",
        ConsoleVarType::String(_) => "string",
    }
}

#[cfg(test)]
#[path = "tests/command/mod.rs"]
mod tests;

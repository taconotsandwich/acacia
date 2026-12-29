#![forbid(unsafe_code)]

pub mod builtin;
pub mod collector;
pub mod command;
pub mod entry;
pub mod parser;
pub mod store;

#[cfg(feature = "tracing-layer")]
pub mod tracing_layer;

pub use builtin::register_builtin_commands;
pub use collector::{CollectedLogEntry, LogCollector, LogCollectorReceiver, LogCollectorSender, SuppressedLogScope};
pub use command::{
    CommandHandler, CommandHandlerFn, CommandRegistry, CommandResult, ConsoleVar, ConsoleVarType, RegisteredCommand,
};
pub use entry::{LogEntry, LogLevel, LogSource};
pub use parser::parse_command;
pub use store::{LevelCounts, LogStore};

#[cfg(feature = "tracing-layer")]
pub use tracing_layer::{ConsoleLogSubscription, ConsoleLogSubscriptions, ConsoleTracingLayer};

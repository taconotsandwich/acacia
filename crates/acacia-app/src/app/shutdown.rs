use alloc::{
    boxed::Box,
    string::{String, ToString},
    sync::Arc,
    vec::Vec,
};
use core::{any::Any, error::Error as CoreError, fmt};

use acacia_core::__private::panic::{AssertUnwindSafe, catch_unwind};
use acacia_ecs::{Resource, World};

use super::App;

type ShutdownHook = Box<dyn FnOnce(&mut World) -> Result<(), Box<dyn CoreError + Send + Sync>> + Send + Sync + 'static>;

struct ShutdownHookRecord {
    name: &'static str,
    hook: ShutdownHook,
}

struct ShutdownHooks(Vec<ShutdownHookRecord>);

impl Resource for ShutdownHooks {}

struct ShutdownResult(Result<(), ShutdownFailure>);

impl Resource for ShutdownResult {}

impl App {
    pub fn add_shutdown_hook(
        &mut self,
        name: &'static str,
        hook: impl FnOnce(&mut World) -> Result<(), Box<dyn CoreError + Send + Sync>> + Send + Sync + 'static,
    ) -> &mut Self {
        assert!(
            self.world.get_resource::<ShutdownResult>().is_none(),
            "cannot register shutdown hook `{name}` after shutdown"
        );
        if self.world.get_resource::<ShutdownHooks>().is_none() {
            self.world.insert_resource(ShutdownHooks(Vec::new()));
        }
        self.world.resource_mut::<ShutdownHooks>().0.push(ShutdownHookRecord {
            name,
            hook: Box::new(hook),
        });
        self
    }

    pub fn shutdown(&mut self) -> Result<(), ShutdownFailure> {
        if let Some(result) = self.world.get_resource::<ShutdownResult>() {
            return result.0.clone();
        }

        let mut failures = Vec::new();
        let hooks = self
            .world
            .remove_resource::<ShutdownHooks>()
            .map_or_else(Vec::new, |hooks| hooks.0);
        for record in hooks.into_iter().rev() {
            match catch_unwind(AssertUnwindSafe(|| (record.hook)(&mut self.world))) {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    let message = error.to_string();
                    let source: Arc<dyn CoreError + Send + Sync> = Arc::from(error);
                    failures.push(ShutdownHookFailure {
                        name: record.name,
                        kind: ShutdownHookFailureKind::Error,
                        message,
                        source: Some(source),
                    });
                }
                Err(payload) => failures.push(ShutdownHookFailure {
                    name: record.name,
                    kind: ShutdownHookFailureKind::Panic,
                    message: panic_message(payload),
                    source: None,
                }),
            }
        }

        let result = if failures.is_empty() {
            Ok(())
        } else {
            Err(ShutdownFailure { failures })
        };
        self.world.insert_resource(ShutdownResult(result.clone()));
        result
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShutdownFailure {
    failures: Vec<ShutdownHookFailure>,
}

impl ShutdownFailure {
    pub fn failures(&self) -> &[ShutdownHookFailure] {
        &self.failures
    }

    pub fn len(&self) -> usize {
        self.failures.len()
    }

    pub fn is_empty(&self) -> bool {
        self.failures.is_empty()
    }
}

impl fmt::Display for ShutdownFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} shutdown hook(s) failed", self.failures.len())?;
        for failure in &self.failures {
            write!(f, "; {failure}")?;
        }
        Ok(())
    }
}

impl core::error::Error for ShutdownFailure {}

#[derive(Clone, Debug)]
pub struct ShutdownHookFailure {
    name: &'static str,
    kind: ShutdownHookFailureKind,
    message: String,
    source: Option<Arc<dyn CoreError + Send + Sync>>,
}

impl PartialEq for ShutdownHookFailure {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.kind == other.kind && self.message == other.message
    }
}

impl Eq for ShutdownHookFailure {}

impl ShutdownHookFailure {
    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn kind(&self) -> ShutdownHookFailureKind {
        self.kind
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for ShutdownHookFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            ShutdownHookFailureKind::Error => {
                write!(f, "`{}` returned an error: {}", self.name, self.message)
            }
            ShutdownHookFailureKind::Panic => {
                write!(f, "`{}` panicked: {}", self.name, self.message)
            }
        }
    }
}

impl CoreError for ShutdownHookFailure {
    fn source(&self) -> Option<&(dyn CoreError + 'static)> {
        self.source.as_deref().map(|error| error as &(dyn CoreError + 'static))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShutdownHookFailureKind {
    Error,
    Panic,
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&'static str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "panic with non-string payload".to_string()
    }
}

use std::{cell::Cell, rc::Rc};

use acacia_editor_protocol::{EditorHostError, EditorHostErrorKind};
use acacia_script_host::editor::EditorDeclarationKind;
use serde_json::Value;

use crate::{
    CodeLoadReason, CodeUnloadReason, EditorContext, EditorEvent, EditorEventKind, EditorSessionError,
    plugins::PluginScope,
};

pub(crate) mod commands;
pub(crate) mod previews;
mod processors;
mod tools;

pub struct EditorPluginSession {
    routes: crate::routes::Invocations,
    context: EditorContext,
    active: Cell<bool>,
    stopping: Cell<bool>,
    tools: tools::Tools,
    previews: previews::Previews,
    pub(crate) windows: Rc<crate::window::Windows>,
    panels: Rc<crate::panels::Panels>,
    inspectors: crate::inspectors::Inspectors,
}

impl EditorPluginSession {
    pub fn new(host: impl Fn(&str, Value) -> Result<Value, String> + 'static) -> Self {
        Self::with_transport(move |request| match request {
            crate::native::HostRequest::Editor { api, arguments } => {
                host(&api, arguments).map_err(|message| EditorHostError {
                    kind: EditorHostErrorKind::HostFailure,
                    message,
                })
            }
            crate::native::HostRequest::ClaimToken => {
                static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1 << 63);
                Ok(serde_json::json!(
                    NEXT.try_update(
                        std::sync::atomic::Ordering::Relaxed,
                        std::sync::atomic::Ordering::Relaxed,
                        |id| id.checked_add(1)
                    )
                    .map_err(|_| EditorHostError {
                        kind: EditorHostErrorKind::State,
                        message: "Window token space exhausted".into(),
                    })?
                ))
            }
            _ => Err(EditorHostError {
                kind: EditorHostErrorKind::State,
                message: "No presentation transport is bound".into(),
            }),
        })
    }

    /// A session of every plugin in this binary over `host`.
    pub(crate) fn with_transport(
        host: impl Fn(crate::native::HostRequest) -> Result<Value, EditorHostError> + 'static,
    ) -> Self {
        Self::scoped(PluginScope::default(), None, host)
    }

    fn scoped(
        plugins: PluginScope,
        project: Option<&std::path::Path>,
        host: impl Fn(crate::native::HostRequest) -> Result<Value, EditorHostError> + 'static,
    ) -> Self {
        let context = EditorContext::scoped(Rc::new(host), plugins, project);
        let windows = Rc::new(crate::window::Windows::new(context.clone()));
        context.set_windows(Rc::downgrade(&windows));
        let panels = Rc::new(crate::panels::Panels::new(context.clone()));
        context.set_panels(Rc::downgrade(&panels));
        let inspectors = crate::inspectors::Inspectors::new(context.clone());
        Self {
            routes: Default::default(),
            context,
            windows,
            panels,
            inspectors,
            active: Cell::new(true),
            stopping: Cell::new(false),
            tools: tools::Tools::default(),
            previews: previews::Previews::default(),
        }
    }

    /// Builds a session of `plugins` for the open `project` over `host` and
    /// stages the saved window state before any extension code runs. The
    /// owner publishes the session before [`Self::start`], so host calls made
    /// while its hooks run can reach it.
    pub(crate) fn stage(
        plugins: PluginScope,
        project: Option<&std::path::Path>,
        host: impl Fn(crate::native::HostRequest) -> Result<Value, EditorHostError> + 'static,
        state: &Value,
    ) -> Result<Rc<Self>, EditorSessionError> {
        let windows = crate::native::SavedWindow::decode_state(state)?;
        let session = Rc::new(Self::scoped(plugins, project, host));
        session.context.with(|| session.windows.stage(windows))?;
        Ok(session)
    }

    /// Runs the load hooks with `reason`, restores and resumes windows, then
    /// enables tools. Returns every failure they reported.
    pub(crate) fn start(&self, reason: CodeLoadReason) -> Vec<String> {
        let arg = reason.as_str();
        let mut failures = self.run_hooks_with_arg("codeLoaded", arg);
        failures.extend(reported(self.call("windowRestore", &Value::Null)));
        failures.extend(self.run_hooks_with_arg("codeInitializing", arg));
        failures.extend(reported(self.call("windowResume", &Value::Null)));
        failures.extend(self.enable_tools());
        failures
    }

    /// Runs play-mode hooks that take no argument.
    pub fn run_hooks(&self, kind: &str) -> Vec<String> {
        self.run_hooks_with_arg(kind, "")
    }

    pub fn run_hooks_with_arg(&self, kind: &str, argument: &str) -> Vec<String> {
        if !self.active.get() {
            return vec!["The Rust editor session has unloaded".into()];
        }
        self.context.with(|| {
            let mut hooks: Vec<_> = self
                .context
                .plugins()
                .declarations()
                .filter_map(|entry| match entry.kind {
                    EditorDeclarationKind::Hook(hook) if hook.kind == kind => Some((entry.plugin, hook)),
                    _ => None,
                })
                .collect();
            hooks.sort_by_key(|(plugin, hook)| (hook.order, *plugin, hook.type_name, hook.method));
            hooks
                .into_iter()
                .filter_map(|(_, hook)| {
                    self.invoke(hook.kind, hook.type_name, hook.method, argument)
                        .err()
                        .map(|error| {
                            format!(
                                "Rust editor {} hook '{}::{}' failed: {error}",
                                kind, hook.type_name, hook.method
                            )
                        })
                })
                .collect()
        })
    }

    pub(crate) fn invoke(
        &self,
        kind: &str,
        type_name: &str,
        method: &str,
        arguments: &str,
    ) -> Result<String, CallbackInvokeError> {
        if !self.active.get() {
            return Err(CallbackInvokeError::SessionUnloaded);
        }
        invoke_callback(self.context.plugins(), kind, type_name, method, arguments)
    }

    pub fn shutdown(&self) -> Vec<String> {
        self.shutdown_with_reason(CodeUnloadReason::Shutdown)
    }

    pub fn shutdown_with_reason(&self, reason: CodeUnloadReason) -> Vec<String> {
        if !self.active.get() || self.stopping.replace(true) {
            return Vec::new();
        }
        let arg = reason.as_str();
        let mut failures = self.run_hooks_with_arg("codeDeinitializing", arg);
        failures.extend(self.context.with(|| self.routes.clear()));
        failures.extend(self.context.with(|| self.windows.retire()));
        failures.extend(self.context.with(|| self.tools.disable()));
        failures.extend(self.context.with(|| self.previews.retire()));
        failures.extend(self.context.with(|| self.inspectors.retire()));
        failures.extend(self.context.with(|| self.panels.retire()));
        failures.extend(self.run_hooks_with_arg("codeUnloading", arg));
        failures.extend(self.context.events.clear());
        self.active.set(false);
        failures
    }

    pub fn call(&self, operation: &str, arguments: &Value) -> Result<Value, EditorSessionError> {
        if !self.active.get() || self.stopping.get() {
            return Err(EditorSessionError::SessionUnloaded);
        }
        self.context.with(|| match operation {
            "routeList" | "routeStart" | "routePoll" | "routeCancel" | "routeAbandon" => self.routes.call(self.context.plugins(), operation, arguments),
            "guiOwns" if arguments["owner"]["kind"] == "inspector" => self.inspectors.call("inspectorOwns", arguments),
            operation if operation.starts_with("inspector") || operation == "componentHook" => self.inspectors.call(operation, arguments),
            "guiOwns" if arguments["owner"]["kind"] == "window" => self.windows.call("windowOwns", &serde_json::json!({"id": arguments["owner"]["id"], "instance": arguments["instance"], "canvas": arguments["canvas"]})),
            operation if operation.starts_with("overlay") || operation.starts_with("settings") || matches!(operation, "guiOwns" | "panelFailures") => self.panels.call(operation, arguments),
            operation if operation.starts_with("window") => self.windows.call(operation, arguments),
            "gizmos" => crate::gizmos::draw_batch(self.context.plugins(), arguments),
            #[cfg(feature = "graph")]
            "graphSchemas" => Ok(crate::graph_schemas::schemas(self.context.plugins())),
            #[cfg(feature = "graph")]
            "graphConnections" => crate::graph_schemas::connections(self.context.plugins(), arguments),
            #[cfg(feature = "graph")]
            "graphValidate" => crate::graph_schemas::validate(self.context.plugins(), arguments),
            #[cfg(feature = "graph")]
            "graphPropertyChoices" => crate::graph_schemas::property_choices(self.context.plugins(), arguments),
            #[cfg(feature = "graph")]
            "graphSubgraphDescriptor" => crate::graph_schemas::subgraph_descriptor(self.context.plugins(), arguments),
            #[cfg(feature = "graph")]
            "graphContextActions" => crate::graph_schemas::context_actions(self.context.plugins(), arguments),
            #[cfg(feature = "graph")]
            "graphExecuteContextAction" => {
                crate::graph_schemas::execute_context_action(self.context.plugins(), arguments)
            }
            #[cfg(feature = "graph")]
            "graphSearchEntries" => crate::graph_schemas::search_entries(self.context.plugins(), arguments),
            #[cfg(feature = "graph")]
            "graphLiveAdapters" => Ok(crate::graph_schemas::live_adapters(self.context.plugins())),
            #[cfg(feature = "graph")]
            "graphLiveMapSnapshot" => crate::graph_schemas::live_map_snapshot(self.context.plugins(), arguments),
            #[cfg(feature = "graph")]
            "graphNodePreviewProviders" => Ok(crate::graph_schemas::node_preview_providers(self.context.plugins())),
            #[cfg(feature = "graph")]
            "graphNodePreview" => crate::graph_schemas::node_preview(self.context.plugins(), arguments),
            "hooks" => Ok(serde_json::json!(
                self.run_hooks(
                    arguments
                        .as_str()
                        .ok_or(EditorSessionError::MissingArgument { name: "hook kind" })?
                )
            )),
            "event" => {
                let mut failures = self.windows.event(arguments);
                let kind_str = arguments["kind"]
                    .as_str()
                    .ok_or(EditorSessionError::MissingArgument {
                        name: "editor event kind",
                    })?;
                let kind = EditorEventKind::from_wire(kind_str).ok_or_else(|| EditorSessionError::InvalidArgument {
                    name: "editor event kind",
                    value: kind_str.to_owned(),
                })?;
                failures.extend(self.context.events.raise(&EditorEvent {
                    kind,
                    data: arguments.clone(),
                }));
                Ok(serde_json::json!(failures))
            }
            "hasCommand" => Ok(serde_json::json!(
                self.has_command(
                    arguments
                        .as_str()
                        .ok_or(EditorSessionError::MissingArgument { name: "command id" })?
                )
            )),
            "command" => commands::execute(self.context.plugins(), arguments),
            "disabledCommands" => Ok(self.disabled_commands()),
            "hasTool" => Ok(serde_json::json!(self.tools.contains(
                arguments
                    .as_str()
                    .ok_or(EditorSessionError::MissingArgument { name: "tool id" })?
            ))),
            "toolAvailable" => Ok(serde_json::json!(self.tools.available(
                arguments
                    .as_str()
                    .ok_or(EditorSessionError::MissingArgument { name: "tool id" })?
            )?)),
            "activateTool" => Ok(serde_json::json!(self.tools.activate(
                arguments
                    .as_str()
                    .ok_or(EditorSessionError::MissingArgument { name: "tool id" })?
            )?)),
            "toolPointer" => self.tools.pointer(arguments),
            "toolHandle" => self.tools.handle(arguments),
            "toolKey" => self.tools.key(arguments),
            "drawTool" => self.tools.draw(arguments),
            "buildProcessors" => self.build_processors(arguments),
            "assetPostprocessors" => Ok(self.asset_postprocessors(arguments)),
            operation if operation.starts_with("assetPreview") => {
                self.previews.call(self.context.plugins(), operation, arguments)
            }
            _ => Err(EditorSessionError::UnknownOperation {
                operation: operation.to_owned(),
            }),
        })
    }

    pub(crate) fn enable_tools(&self) -> Vec<String> {
        if !self.active.get() || self.stopping.get() {
            return vec!["The Rust editor session has unloaded".into()];
        }
        self.context.with(|| self.tools.enable(self.context.plugins()))
    }

    /// Bitmask of [`EditorEventKind`] bits this session listens to through
    /// registered handlers or open editor windows.
    pub fn subscribed_events(&self) -> u32 {
        if !self.active.get() || self.stopping.get() {
            return 0;
        }
        let mut mask = self.context.events.subscribed_mask();
        if self.windows.has_open_windows() {
            mask |= EditorEventKind::SelectionChanged.bit()
                | EditorEventKind::HierarchyChanged.bit()
                | EditorEventKind::AssetsChanged.bit();
        }
        mask
    }
}

fn reported(result: Result<Value, EditorSessionError>) -> Vec<String> {
    match result {
        Ok(value) => serde_json::from_value(value).unwrap_or_else(|error| vec![error.to_string()]),
        Err(error) => vec![error.to_string()],
    }
}

/// Panic payload text caught at an extension callback boundary.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub(crate) struct CallbackPanic(pub(crate) String);

impl From<CallbackPanic> for EditorSessionError {
    fn from(panic: CallbackPanic) -> Self {
        Self::CallbackPanicked(panic.0)
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum CallbackInvokeError {
    #[error("The Rust editor session has unloaded")]
    SessionUnloaded,
    #[error("No executable Rust {kind} handler for '{target}'")]
    MissingHandler { kind: String, target: String },
    #[error("More than one Rust {kind} handler for '{target}'")]
    DuplicateHandler { kind: String, target: String },
    #[error("{0}")]
    Panicked(#[source] CallbackPanic),
    #[error("{0}")]
    Returned(String),
}

pub(crate) fn invoke_raw_callback(
    invoke: fn(&str) -> Result<String, String>,
    arguments: &str,
) -> Result<String, CallbackInvokeError> {
    catch_panic(
        || invoke(arguments).map_err(CallbackInvokeError::Returned),
        |panic| CallbackInvokeError::Panicked(CallbackPanic(panic)),
    )
}

fn invoke_callback(
    plugins: &PluginScope,
    kind: &str,
    type_name: &str,
    method: &str,
    arguments: &str,
) -> Result<String, CallbackInvokeError> {
    let mut callbacks = plugins
        .callbacks()
        .filter(|callback| callback.kind == kind && callback.type_name == type_name && callback.method == method);
    let callback = callbacks.next().ok_or_else(|| CallbackInvokeError::MissingHandler {
        kind: kind.to_owned(),
        target: format!("{type_name}::{method}"),
    })?;
    if callbacks.next().is_some() {
        return Err(CallbackInvokeError::DuplicateHandler {
            kind: kind.to_owned(),
            target: format!("{type_name}::{method}"),
        });
    }
    invoke_raw_callback(callback.invoke, arguments)
}

pub(crate) fn catch_panic<T, E>(
    callback: impl FnOnce() -> Result<T, E>,
    on_panic: impl FnOnce(String) -> E,
) -> Result<T, E> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback)).map_err(|panic| {
        let message = panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()))
            .unwrap_or_else(|| "The callback panicked".to_owned());
        on_panic(message)
    })?
}

pub(crate) fn catch_callback<T>(callback: impl FnOnce() -> T) -> Result<T, CallbackPanic> {
    catch_panic(|| Ok(callback()), CallbackPanic)
}

impl Drop for EditorPluginSession {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

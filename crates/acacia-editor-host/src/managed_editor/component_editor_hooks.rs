use super::rust_editor::WeakRustEditor;
use super::{ExtensionInvocations, ExtensionProvider, ManagedComponentEditors, RustEditor};
use acacia_editor::session::{
    ComponentEditorHook, ComponentEditorHooks, ComponentEditorOutcome, ComponentEditorTarget,
};
use std::{cell::RefCell, collections::BTreeMap, thread::ThreadId};

thread_local! {
    static EDITORS: RefCell<BTreeMap<u64, WeakRustEditor>> = const { RefCell::new(BTreeMap::new()) };
}

struct RustInvocation {
    token: u64,
    owner: ThreadId,
}
impl std::fmt::Debug for RustInvocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Rust editor invocation")
    }
}
impl RustInvocation {
    fn bind(editor: &RustEditor) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let token = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        EDITORS.with(|editors| editors.borrow_mut().insert(token, editor.downgrade()));
        Self {
            token,
            owner: std::thread::current().id(),
        }
    }
    fn call(&self, arguments: serde_json::Value) -> Result<serde_json::Value, String> {
        if self.owner != std::thread::current().id() {
            return Err("Rust component editor hooks must run on their session thread".into());
        }
        let editor = EDITORS
            .with(|editors| {
                editors
                    .borrow()
                    .get(&self.token)
                    .and_then(WeakRustEditor::upgrade)
            })
            .ok_or("The Rust component editor code has unloaded")?;
        let _detached = super::live_host::DetachedHostScope::enter();
        editor.call("componentHook", arguments)
    }
}
impl Drop for RustInvocation {
    fn drop(&mut self) {
        if self.owner == std::thread::current().id() {
            EDITORS.with(|editors| editors.borrow_mut().remove(&self.token));
        }
    }
}

#[derive(Debug)]
struct ExtensionComponentEditors {
    providers: BTreeMap<String, ExtensionProvider>,
    rust: BTreeMap<ExtensionProvider, RustInvocation>,
}
pub(super) fn hooks(
    invocations: &ExtensionInvocations,
    rust: &[RustEditor],
) -> Option<Box<dyn ComponentEditorHooks + Send>> {
    let executable: Vec<_> = rust.iter().map(RustEditor::provider).collect();
    let providers: BTreeMap<_, _> = invocations
        .component_editors(&executable)
        .filter_map(|key| {
            invocations
                .component_editor(key)
                .ok()
                .map(|provider| (key.to_owned(), provider))
        })
        .collect();
    if providers.is_empty() {
        return None;
    }
    let rust = rust
        .iter()
        .filter(|editor| providers.values().any(|owner| *owner == editor.provider()))
        .map(|editor| (editor.provider(), RustInvocation::bind(editor)))
        .collect();
    Some(Box::new(ExtensionComponentEditors { providers, rust }))
}
impl ComponentEditorHooks for ExtensionComponentEditors {
    fn run(
        &mut self,
        hook: ComponentEditorHook<'_>,
        target: &ComponentEditorTarget<'_>,
    ) -> Result<ComponentEditorOutcome, String> {
        match *self
            .providers
            .get(target.component_type)
            .ok_or("The component editor has no provider")?
        {
            ExtensionProvider::CoreClr => ManagedComponentEditors.run(hook, target),
            provider => {
                let request = super::component_editors::request_json(hook, target)?;
                let reply = self
                    .rust
                    .get(&provider)
                    .ok_or("The Rust component editor code is unavailable")?
                    .call(serde_json::from_str(&request).map_err(|error| error.to_string())?)?;
                super::component_editors::parse_reply(&reply.to_string())
            }
        }
    }
}

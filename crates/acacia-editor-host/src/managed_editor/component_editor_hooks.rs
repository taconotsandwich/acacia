use super::{ExtensionInvocations, ExtensionProvider, ManagedComponentEditors};
use acacia_editor::session::{
    ComponentEditorHook, ComponentEditorHooks, ComponentEditorOutcome, ComponentEditorTarget,
};
use acacia_editor_rs::LoadedEditorImage;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::{Rc, Weak},
    thread::ThreadId,
};

thread_local! {
    static IMAGES: RefCell<BTreeMap<u64, Weak<LoadedEditorImage>>> = const { RefCell::new(BTreeMap::new()) };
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
    fn bind(image: &Rc<LoadedEditorImage>) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let token = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        IMAGES.with(|images| images.borrow_mut().insert(token, Rc::downgrade(image)));
        Self {
            token,
            owner: std::thread::current().id(),
        }
    }
    fn call(&self, arguments: serde_json::Value) -> Result<serde_json::Value, String> {
        if self.owner != std::thread::current().id() {
            return Err("Rust component editor hooks must run on their session thread".into());
        }
        let image = IMAGES
            .with(|images| images.borrow().get(&self.token).and_then(Weak::upgrade))
            .ok_or("The Rust component editor image has unloaded")?;
        let _detached = super::live_host::DetachedHostScope::enter();
        image.call("componentHook", arguments, None)
    }
}
impl Drop for RustInvocation {
    fn drop(&mut self) {
        if self.owner == std::thread::current().id() {
            IMAGES.with(|images| images.borrow_mut().remove(&self.token));
        }
    }
}

#[derive(Debug)]
struct ExtensionComponentEditors {
    providers: BTreeMap<String, ExtensionProvider>,
    rust: Option<RustInvocation>,
}
pub(super) fn hooks(
    invocations: &ExtensionInvocations,
    image: Option<&Rc<LoadedEditorImage>>,
) -> Option<Box<dyn ComponentEditorHooks + Send>> {
    let providers: BTreeMap<_, _> = invocations
        .component_editors(image.is_some())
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
    let rust = image
        .filter(|_| {
            providers
                .values()
                .any(|provider| *provider == ExtensionProvider::Rust)
        })
        .map(RustInvocation::bind);
    Some(Box::new(ExtensionComponentEditors { providers, rust }))
}
impl ComponentEditorHooks for ExtensionComponentEditors {
    fn run(
        &mut self,
        hook: ComponentEditorHook<'_>,
        target: &ComponentEditorTarget<'_>,
    ) -> Result<ComponentEditorOutcome, String> {
        match self
            .providers
            .get(target.component_type)
            .ok_or("The component editor has no provider")?
        {
            ExtensionProvider::CoreClr => ManagedComponentEditors.run(hook, target),
            ExtensionProvider::Rust => {
                let request = super::component_editors::request_json(hook, target)?;
                let reply = self
                    .rust
                    .as_ref()
                    .ok_or("The Rust component editor image is unavailable")?
                    .call(serde_json::from_str(&request).map_err(|error| error.to_string())?)?;
                super::component_editors::parse_reply(&reply.to_string())
            }
        }
    }
}

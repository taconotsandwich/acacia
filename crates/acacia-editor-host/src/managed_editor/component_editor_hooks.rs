use super::rust_editor::BoundRustEditor;
use super::{ExtensionInvocations, ExtensionProvider, ManagedComponentEditors, RustEditor};
use acacia_editor::session::{
    ComponentEditorHook, ComponentEditorHooks, ComponentEditorOutcome, ComponentEditorTarget,
};
use std::collections::BTreeMap;

#[derive(Debug)]
struct ExtensionComponentEditors {
    providers: BTreeMap<String, ExtensionProvider>,
    rust: BTreeMap<ExtensionProvider, BoundRustEditor>,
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
        .map(|editor| (editor.provider(), BoundRustEditor::bind(editor)))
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
                    .call(
                        "componentHook",
                        serde_json::from_str(&request).map_err(|error| error.to_string())?,
                    )?;
                super::component_editors::parse_reply(&reply.to_string())
            }
        }
    }
}

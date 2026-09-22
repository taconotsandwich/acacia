use std::collections::BTreeMap;

use acacia_script_manifest::editor::DeclarationError;

use super::ManagedEditorDeclarations;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionProvider {
    CoreClr,
    Rust,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtensionInvocations {
    coreclr: bool,
    commands: BTreeMap<String, Result<ExtensionProvider, String>>,
    windows: BTreeMap<String, Result<ExtensionProvider, String>>,
}

/// Producer ownership belongs to the loaded session, not the declaration artifact.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadedEditorDeclarations {
    pub document: ManagedEditorDeclarations,
    pub invocations: ExtensionInvocations,
}

impl LoadedEditorDeclarations {
    pub fn from_provider(document: ManagedEditorDeclarations, provider: ExtensionProvider) -> Self {
        let mut invocations = ExtensionInvocations {
            coreclr: provider == ExtensionProvider::CoreClr,
            ..Default::default()
        };
        for command in &document.commands {
            insert(&mut invocations.commands, &command.id, Ok(provider));
        }
        for window in &document.windows {
            insert(&mut invocations.windows, &window.id, Ok(provider));
        }
        Self {
            document,
            invocations,
        }
    }

    /// Compose `other` after `self`. Identities both documents declare are
    /// rejected before any route changes.
    pub fn append(
        &mut self,
        other: Self,
        producer: &str,
        other_producer: &str,
    ) -> Result<(), DeclarationError> {
        self.document.append(other.document, producer, other_producer)?;
        self.invocations.coreclr |= other.invocations.coreclr;
        for (id, provider) in other.invocations.commands {
            insert(&mut self.invocations.commands, &id, provider);
        }
        for (id, provider) in other.invocations.windows {
            insert(&mut self.invocations.windows, &id, provider);
        }
        Ok(())
    }
}

impl ExtensionInvocations {
    pub fn uses_coreclr(&self) -> bool {
        self.coreclr
    }
    pub fn command(&self, id: &str) -> Result<ExtensionProvider, String> {
        resolve(&self.commands, id, "command")
    }

    pub fn window(&self, id: &str) -> Result<ExtensionProvider, String> {
        resolve(&self.windows, id, "window")
    }
}

fn insert(
    routes: &mut BTreeMap<String, Result<ExtensionProvider, String>>,
    id: &str,
    provider: Result<ExtensionProvider, String>,
) {
    match routes.entry(id.to_owned()) {
        std::collections::btree_map::Entry::Vacant(entry) => {
            entry.insert(provider);
        }
        std::collections::btree_map::Entry::Occupied(mut entry) => {
            let _ = entry.insert(Err(format!(
                "Editor extension '{id}' has more than one declaration; its provider is ambiguous."
            )));
        }
    }
}

fn resolve(
    routes: &BTreeMap<String, Result<ExtensionProvider, String>>,
    id: &str,
    kind: &str,
) -> Result<ExtensionProvider, String> {
    routes.get(id).cloned().unwrap_or_else(|| {
        Err(format!(
            "Editor {kind} '{id}' is not registered in this session."
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declarations(id: &str, provider: ExtensionProvider) -> LoadedEditorDeclarations {
        LoadedEditorDeclarations::from_provider(
            ManagedEditorDeclarations {
                commands: vec![super::super::CommandDeclaration {
                    id: id.into(),
                    display_name: id.into(),
                    category: "Test".into(),
                    description: String::new(),
                }],
                ..Default::default()
            },
            provider,
        )
    }

    #[test]
    fn merged_declarations_retain_their_invocation_provider() {
        let mut loaded = declarations("managed", ExtensionProvider::CoreClr);
        loaded
            .append(
                declarations("rust", ExtensionProvider::Rust),
                "managed editor",
                "Rust editor",
            )
            .unwrap();
        assert_eq!(
            loaded.invocations.command("managed"),
            Ok(ExtensionProvider::CoreClr)
        );
        assert_eq!(
            loaded.invocations.command("rust"),
            Ok(ExtensionProvider::Rust)
        );
        assert!(loaded.invocations.command("absent").is_err());
    }

    #[test]
    fn conflicting_providers_cannot_dispatch_by_load_order() {
        for (first, second) in [
            (ExtensionProvider::CoreClr, ExtensionProvider::Rust),
            (ExtensionProvider::Rust, ExtensionProvider::CoreClr),
        ] {
            let mut loaded = declarations("shared", first);
            let error = loaded
                .append(declarations("shared", second), "first", "second")
                .unwrap_err()
                .to_string();
            assert!(error.contains("'first' and 'second'"), "{error}");
            assert_eq!(loaded.invocations.command("shared"), Ok(first));
        }
    }
}

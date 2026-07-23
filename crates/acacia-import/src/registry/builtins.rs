use super::ImporterRegistry;

mod packages;

impl ImporterRegistry {
    /// Create a registry pre-populated with all built-in importers.
    pub fn with_defaults() -> Self {
        Self::with_package_filter(|_| true)
    }

    pub fn with_package_filter(package_enabled: impl Fn(&str) -> bool) -> Self {
        let mut registry = Self::new();
        registry.register_builtin(crate::copy_importer::CopyImporter);
        packages::register_enabled_importers(&mut registry, package_enabled);
        registry.register_builtin(crate::node_importer::NodeImporter);
        registry
    }
}

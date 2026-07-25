use super::ImporterRegistry;

mod packages;

impl ImporterRegistry {
    /// Create a registry pre-populated with all built-in importers.
    pub fn with_defaults(
        engine_identity: impl Into<String>,
    ) -> Result<Self, acacia_asset::ImporterCatalogError> {
        Self::with_package_filter(engine_identity, |_| true)
    }

    pub fn with_package_filter(
        engine_identity: impl Into<String>,
        package_enabled: impl Fn(&str) -> bool,
    ) -> Result<Self, acacia_asset::ImporterCatalogError> {
        let mut registry = Self::new(engine_identity)?;
        registry.register_builtin(crate::copy_importer::CopyImporter);
        packages::register_enabled_importers(&mut registry, package_enabled);
        registry.register_builtin(crate::node_importer::NodeImporter);
        Ok(registry)
    }
}

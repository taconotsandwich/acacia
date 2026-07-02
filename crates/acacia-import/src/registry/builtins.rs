use acacia_asset::PlatformProfile;
use acacia_engine_packages::ResolvedEnginePackages;

use super::ImporterRegistry;

mod packages;

impl ImporterRegistry {
    /// Create a registry pre-populated with all built-in importers, using the
    /// default `desktop` profile to seed importers that consume per-platform
    /// settings.
    pub fn with_defaults() -> Self {
        Self::with_profile(PlatformProfile::default())
    }

    /// Create a registry tuned for a specific platform profile. Importers
    /// that consume per-platform overrides (currently only `ImageImporter`)
    /// are seeded with the profile's texture-format and size-cap values.
    pub fn with_profile(profile: PlatformProfile) -> Self {
        Self::with_profile_and_filter(profile, |_| true)
    }

    pub fn with_profile_and_packages(
        profile: PlatformProfile,
        packages: &ResolvedEnginePackages,
    ) -> Self {
        Self::with_profile_and_filter(profile, |package| packages.contains(package))
    }

    fn with_profile_and_filter(
        profile: PlatformProfile,
        package_enabled: impl Fn(&str) -> bool,
    ) -> Self {
        let mut registry = Self::new(crate::copy_importer::CopyImporter);
        packages::register_enabled_importers(&mut registry, &profile, package_enabled);
        registry.register(crate::node_importer::NodeImporter);
        registry
    }
}

use crate::host::EditorHostValue;

#[path = "assets/browser.rs"]
mod browser;
#[path = "assets/creation.rs"]
mod creation;
#[path = "assets/editing.rs"]
mod editing;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "assets/ui.rs"]
mod ui;

type AssetDescriptorProvider = fn(&str) -> Option<EditorHostValue>;

const ASSET_DESCRIPTOR_PROVIDERS: &[AssetDescriptorProvider] = &[
    creation::descriptor,
    browser::descriptor,
    editing::descriptor,
    #[cfg(feature = "editor-package-acacia-ui")]
    ui::descriptor,
];

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    ASSET_DESCRIPTOR_PROVIDERS
        .iter()
        .find_map(|descriptor| descriptor(route))
}

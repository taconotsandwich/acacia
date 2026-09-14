use slint::{ModelRc, SharedString, VecModel};

/// Wrap a list of owned ids into a Slint `[string]` model for a bridge property.
pub(super) fn string_model(values: Vec<String>) -> ModelRc<SharedString> {
    let rows = values
        .into_iter()
        .map(SharedString::from)
        .collect::<Vec<_>>();
    ModelRc::new(VecModel::from(rows))
}

use slint::{Model, ModelRc, SharedString, VecModel};

/// Wrap a list of owned ids into a Slint `[string]` model for a bridge property.
pub(super) fn string_model(values: Vec<String>) -> ModelRc<SharedString> {
    let rows = values
        .into_iter()
        .map(SharedString::from)
        .collect::<Vec<_>>();
    ModelRc::new(VecModel::from(rows))
}

/// Collect a Slint `[string]` model into owned ids.
pub(super) fn id_vec(model: &ModelRc<SharedString>) -> Vec<String> {
    model.iter().map(|value| value.to_string()).collect()
}

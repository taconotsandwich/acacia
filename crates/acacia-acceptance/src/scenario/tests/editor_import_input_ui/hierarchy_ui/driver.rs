use std::{fmt, path::Path};

use super::{
    fixture::{CAMERA_ID, SPRITE_ID, WORLD_ROOT_ID},
    qualify_mixed_dimension_drop, qualify_multiple_root_drag, CallbackDropZone,
    HierarchyCallbackObservation, HierarchyUiFixture, QualifiedMixedDimensionRejection,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct HierarchyCallbackRequest {
    pub source_id: String,
    pub target_id: String,
    pub drop_zone: CallbackDropZone,
    pub selected_node_id: Option<String>,
}

pub(super) trait HeadlessSlintHierarchyCallback {
    fn invoke(
        &mut self,
        project_root: &Path,
        request: &HierarchyCallbackRequest,
    ) -> Result<HierarchyCallbackObservation, String>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct HierarchyUiExecutionError {
    message: String,
}

impl fmt::Display for HierarchyUiExecutionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for HierarchyUiExecutionError {}

pub(super) fn run_multiple_root_callback(
    driver: &mut impl HeadlessSlintHierarchyCallback,
) -> Result<(), HierarchyUiExecutionError> {
    let request = HierarchyCallbackRequest {
        source_id: CAMERA_ID.to_owned(),
        target_id: WORLD_ROOT_ID.to_owned(),
        drop_zone: CallbackDropZone::Before,
        selected_node_id: None,
    };
    let observation = invoke_with_isolated_fixture(driver, &request)?;
    qualify_multiple_root_drag(&observation).map_err(|error| HierarchyUiExecutionError {
        message: format!("multiple-root hierarchy callback did not qualify: {error}"),
    })
}

pub(super) fn run_mixed_dimension_callback(
    driver: &mut impl HeadlessSlintHierarchyCallback,
) -> Result<QualifiedMixedDimensionRejection, HierarchyUiExecutionError> {
    let request = HierarchyCallbackRequest {
        source_id: SPRITE_ID.to_owned(),
        target_id: WORLD_ROOT_ID.to_owned(),
        drop_zone: CallbackDropZone::Inside,
        selected_node_id: Some(SPRITE_ID.to_owned()),
    };
    let observation = invoke_with_isolated_fixture(driver, &request)?;
    qualify_mixed_dimension_drop(&observation).map_err(|error| HierarchyUiExecutionError {
        message: format!("mixed-dimension hierarchy callback did not qualify: {error}"),
    })
}

fn invoke_with_isolated_fixture(
    driver: &mut impl HeadlessSlintHierarchyCallback,
    request: &HierarchyCallbackRequest,
) -> Result<HierarchyCallbackObservation, HierarchyUiExecutionError> {
    let fixture = HierarchyUiFixture::copy();
    let result = driver.invoke(fixture.working_root(), request);
    fixture.finish();
    result.map_err(|message| HierarchyUiExecutionError {
        message: format!("headless Slint hierarchy callback failed to execute: {message}"),
    })
}

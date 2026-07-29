#![cfg(unix)]

mod contract;
mod driver;
mod expected;
mod fixture;
mod mixed_dimension;
mod multiple_roots;
mod process_driver;

use contract::{CallbackDropZone, HierarchyCallbackObservation};
use driver::{
    run_mixed_dimension_callback, run_multiple_root_callback, HeadlessSlintHierarchyCallback,
    HierarchyCallbackRequest,
};
use fixture::HierarchyUiFixture;
use mixed_dimension::{qualify_mixed_dimension_drop, QualifiedMixedDimensionRejection};
use multiple_roots::qualify_multiple_root_drag;

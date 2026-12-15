use std::fmt;

use acacia_editor_host::world_view::extensions::WorldViewAssetStatus;
use uuid::Uuid;

/// Per-node or UI restore failure encountered while applying a live PlayMode snapshot.
#[derive(Debug)]
pub enum RuntimeSnapshotError {
    NodeNotLoaded {
        id: Uuid,
        name: String,
    },
    NodeOutsideWorld {
        id: Uuid,
        name: String,
    },
    MissingTransform3D {
        id: Uuid,
        name: String,
    },
    MissingTransform2D {
        id: Uuid,
        name: String,
    },
    NonNormalizableRotation3D {
        id: Uuid,
        name: String,
    },
    NonFiniteRotation2D {
        id: Uuid,
        name: String,
    },
    NonFiniteTransformField {
        id: Uuid,
        name: String,
        field: &'static str,
        index: usize,
    },
    UIRestore(Box<acacia_editor_host::world_view::WorldViewError>),
}

impl fmt::Display for RuntimeSnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NodeNotLoaded { id, name } => {
                write!(f, "runtime node {id} ({name}) is not loaded in the render world")
            }
            Self::NodeOutsideWorld { id, name } => {
                write!(f, "runtime node {id} ({name}) resolved outside the loaded render world")
            }
            Self::MissingTransform3D { id, name } => write!(
                f,
                "runtime node {id} ({name}) has a 3D transform, but the render entity has no Transform3D"
            ),
            Self::MissingTransform2D { id, name } => write!(
                f,
                "runtime node {id} ({name}) has a 2D transform, but the render entity has no Transform2D"
            ),
            Self::NonNormalizableRotation3D { id, name } => {
                write!(f, "runtime node {id} ({name}) has a non-normalizable 3D rotation")
            }
            Self::NonFiniteRotation2D { id, name } => {
                write!(f, "runtime node {id} ({name}) transform rotation must be finite")
            }
            Self::NonFiniteTransformField { id, name, field, index } => {
                write!(
                    f,
                    "runtime node {id} ({name}) transform {field}[{index}] must be finite"
                )
            }
            Self::UIRestore(source) => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for RuntimeSnapshotError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::UIRestore(source) => Some(source.as_ref()),
            _ => None,
        }
    }
}

/// Failure operating the editor World View renderer.
#[derive(Debug)]
pub enum ViewportError {
    RendererStage(Box<acacia_editor_host::world_view::WorldViewError>),
    ApplyAuthoredPipeline(Box<acacia_render::config::RenderConfigError>),
    MissingFrameTarget,
    RenderFailed(acacia_render::frame_target::FrameTargetError),
    FrameUnavailable,
    DeviceLost,
    DeviceLostDuringCapture,
    CaptureTimeoutOverflow,
    CaptureTimeout,
    EngineFailure,
    GpuUnavailable,
    PreviousReadbackFailed,
    CurrentReadbackFailed,
    UnresolvedCaptureAssets(Box<WorldViewAssetStatus>),
    NoPresentedFrame,
    NoGpuDevice,
    PresentedFrameReadback(Box<acacia_gpu::GpuError>),
    OpenImportStore(Box<acacia_asset::AssetRegistryError>),
    SyncProjectImports(Box<acacia_asset::AssetRegistryError>),
    ReadImportOutput(Box<acacia_asset::AssetRegistryError>),
    MissingComponentRegistry,
    MissingProjectRoot,
    Canonicalize(Box<acacia_editor_host::world_view::WorldViewError>),
    WorldLoad(Box<acacia_node::NodeError>),
    CyclicHierarchy,
    InvalidNodeName {
        id: Uuid,
        reason: &'static str,
    },
    DuplicateNodeUuid {
        id: Uuid,
    },
    MissingRootNode,
    ComponentPayload {
        component: String,
        source: Box<acacia_node::file::ComponentPayloadError>,
    },
    UnknownComponent {
        descriptor_id: String,
    },
    EnablementUnsupported {
        component: String,
    },
    ComponentFields {
        component: String,
        source: Box<acacia_node::file::ComponentPayloadError>,
    },
    PrepareWorld(Box<acacia_asset::AssetRegistryError>),
    RuntimeSnapshot(Vec<RuntimeSnapshotError>),
}

impl fmt::Display for ViewportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RendererStage(source) => write!(f, "{source}"),
            Self::ApplyAuthoredPipeline(source) => write!(f, "{source}"),
            Self::MissingFrameTarget => write!(f, "viewport frame target is missing"),
            Self::RenderFailed(source) => write!(f, "{source}"),
            Self::FrameUnavailable => write!(f, "viewport frame could not render"),
            Self::DeviceLost => write!(f, "viewport GPU device was lost"),
            Self::DeviceLostDuringCapture => write!(f, "viewport GPU device was lost during capture"),
            Self::CaptureTimeoutOverflow => write!(f, "viewport capture timeout is too large"),
            Self::CaptureTimeout => write!(f, "viewport capture exceeded its timeout"),
            Self::EngineFailure => write!(f, "viewport rendering stopped after an engine failure"),
            Self::GpuUnavailable => write!(f, "viewport capture requires an available GPU device"),
            Self::PreviousReadbackFailed => {
                write!(f, "previous viewport readback failed or exceeded the capture timeout")
            }
            Self::CurrentReadbackFailed => {
                write!(f, "current viewport readback failed or exceeded the capture timeout")
            }
            Self::UnresolvedCaptureAssets(assets) => write!(
                f,
                "viewport capture has unresolved runtime asset dependencies: \
                 sprites={}, animation_clips={}, tilesets={}, tile_data={}, \
                 ui_documents={}, shape_profiles={}, loading={}, failed={}, missing={}",
                assets.sprites,
                assets.anim_clips,
                assets.tilesets,
                assets.tile_data,
                assets.ui_documents,
                assets.shape_profiles,
                assets.loading,
                assets.failed,
                assets.missing,
            ),
            Self::NoPresentedFrame => write!(f, "the view has shown no frame"),
            Self::NoGpuDevice => write!(f, "the view has no GPU device"),
            Self::PresentedFrameReadback(source) => write!(f, "game view readback failed: {source}"),
            Self::OpenImportStore(source) => write!(f, "failed to open project import store: {source}"),
            Self::SyncProjectImports(source) => write!(f, "failed to sync project imports: {source}"),
            Self::ReadImportOutput(source) => write!(f, "failed to read target import output: {source}"),
            Self::MissingComponentRegistry => write!(f, "node component registry is not registered"),
            Self::MissingProjectRoot => write!(f, "project root is required to load node instances"),
            Self::Canonicalize(source) => write!(f, "{source}"),
            Self::WorldLoad(source) => write!(f, "world load failed: {source}"),
            Self::CyclicHierarchy => write!(f, "world load failed: cyclic or unreachable hierarchy detected"),
            Self::InvalidNodeName { id, reason } => write!(f, "world load failed: node {id}: {reason}"),
            Self::DuplicateNodeUuid { id } => write!(f, "world load failed: duplicate node uuid {id}"),
            Self::MissingRootNode => write!(f, "world load failed: node file must have at least one root node"),
            Self::ComponentPayload { component, source } => {
                write!(f, "world load failed: component '{component}': {source}")
            }
            Self::UnknownComponent { descriptor_id } => {
                write!(f, "world load failed: unknown component {descriptor_id}")
            }
            Self::EnablementUnsupported { component } => {
                write!(
                    f,
                    "world load failed: component '{component}' does not support enablement metadata"
                )
            }
            Self::ComponentFields { component, source } => {
                write!(f, "world load failed: component '{component}': {source}")
            }
            Self::PrepareWorld(source) => write!(f, "world preparation failed: {source}"),
            Self::RuntimeSnapshot(issues) => {
                for (index, issue) in issues.iter().enumerate() {
                    if index > 0 {
                        write!(f, "; ")?;
                    }
                    write!(f, "{issue}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for ViewportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ApplyAuthoredPipeline(source) => Some(source.as_ref()),
            Self::RenderFailed(source) => Some(source),
            Self::PresentedFrameReadback(source) => Some(source.as_ref()),
            Self::OpenImportStore(source)
            | Self::SyncProjectImports(source)
            | Self::ReadImportOutput(source)
            | Self::PrepareWorld(source) => Some(source.as_ref()),
            Self::RendererStage(source) | Self::Canonicalize(source) => Some(source.as_ref()),
            Self::WorldLoad(source) => Some(source.as_ref()),
            Self::ComponentPayload { source, .. } | Self::ComponentFields { source, .. } => Some(source.as_ref()),
            _ => None,
        }
    }
}

use acacia_ecs::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::spawn::{SpawnOptions, SpawnPlacement};

use super::failure;
use acacia_node::{NodeFile, NodeRootPlacement};

pub(super) fn root_placement(
    file: &NodeFile,
    options: SpawnOptions,
    world: Option<&World>,
) -> Result<Option<NodeRootPlacement>, StatusCode> {
    #[cfg(not(feature = "dimension-2d"))]
    if matches!(options.placement, Some(SpawnPlacement::D2 { .. })) {
        return Err(failure(
            StatusCode::DimensionMismatch,
            "2D placement requires the 2D engine package",
        ));
    }
    #[cfg(not(feature = "dimension-3d"))]
    if matches!(options.placement, Some(SpawnPlacement::D3 { .. })) {
        return Err(failure(
            StatusCode::DimensionMismatch,
            "3D placement requires the 3D engine package",
        ));
    }
    let root = file
        .nodes
        .iter()
        .find(|node| node.parent.is_none())
        .expect("validated root");
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    let _ = root;
    let dimension = acacia_node::node_file_root_dimension(file)
        .map_err(|e| failure(StatusCode::InvalidArgument, &e.to_string()))?;
    let placement = match options.placement {
        Some(SpawnPlacement::D2 { .. }) if dimension != acacia_node::NodeDimension::D2 => {
            return Err(failure(
                StatusCode::DimensionMismatch,
                "2D placement requires a 2D root",
            ));
        }
        Some(SpawnPlacement::D3 { .. }) if dimension != acacia_node::NodeDimension::D3 => {
            return Err(failure(
                StatusCode::DimensionMismatch,
                "3D placement requires a 3D root",
            ));
        }
        Some(SpawnPlacement::D2 {
            position,
            rotation,
            scale,
        }) => {
            #[cfg(feature = "dimension-2d")]
            {
                Some(NodeRootPlacement::D2(
                    acacia_node::load::local_transform_2d_from_data(
                        root.id,
                        &acacia_node::TransformData2D {
                            position,
                            rotation,
                            scale,
                        },
                    )
                    .map_err(|e| failure(StatusCode::InvalidArgument, &e.to_string()))?,
                ))
            }
            #[cfg(not(feature = "dimension-2d"))]
            {
                let _ = (position, rotation, scale);
                return Err(failure(
                    StatusCode::DimensionMismatch,
                    "2D package is unavailable",
                ));
            }
        }
        Some(SpawnPlacement::D3 {
            position,
            rotation,
            scale,
        }) => {
            #[cfg(feature = "dimension-3d")]
            {
                Some(NodeRootPlacement::D3(
                    acacia_node::load::local_transform_from_data(
                        root.id,
                        &acacia_node::TransformData3D {
                            position,
                            rotation,
                            scale,
                        },
                    )
                    .map_err(|e| failure(StatusCode::InvalidArgument, &e.to_string()))?,
                ))
            }
            #[cfg(not(feature = "dimension-3d"))]
            {
                let _ = (position, rotation, scale);
                return Err(failure(
                    StatusCode::DimensionMismatch,
                    "3D package is unavailable",
                ));
            }
        }
        None => None,
    };
    let Some((world, parent)) = world.zip(options.parent) else {
        return Ok(placement);
    };
    if !options.keep_world_pose && options.placement.is_none() {
        return Ok(placement);
    }
    // A general parent has no world pose: the root under it is a transform
    // root, so its world pose is its local.
    if acacia_node::node_dimension(world, parent) == Some(acacia_node::NodeDimension::General) {
        return Ok(placement);
    }
    match dimension {
        acacia_node::NodeDimension::General => Ok(None),
        #[cfg(feature = "dimension-2d")]
        acacia_node::NodeDimension::D2 => {
            use acacia_ecs::transform2d::{
                GlobalTransform2D, LocalTransform2D, decompose_affine_2d,
            };
            let pose = match placement {
                Some(NodeRootPlacement::D2(pose)) => pose,
                _ => acacia_node::load::local_transform_2d_from_data(
                    root.id,
                    &root.transform_2d.clone().unwrap_or_default(),
                )
                .map_err(|e| failure(StatusCode::InvalidArgument, &e.to_string()))?,
            };
            let parent_pose = world
                .get_component::<GlobalTransform2D>(parent)
                .ok_or_else(|| {
                    failure(
                        StatusCode::ComponentNotFound,
                        "spawn parent has no 2D world pose",
                    )
                })?;
            let affine = parent_pose.affine();
            if !affine.is_finite() || affine.matrix2.determinant() == 0.0 {
                return Err(failure(
                    StatusCode::InvalidArgument,
                    "spawn parent world pose is singular",
                ));
            }
            // The local flips y when exactly one of the parent and the
            // pose does, so composing it under the parent gives back the
            // pose's own flips.
            let (scale, rotation, position) = decompose_affine_2d(
                affine.inverse() * pose.affine(),
                (parent_pose.scale.y < 0.0) != (pose.scale.y < 0.0),
            );
            let local = acacia_node::load::validate_root_transform_2d_override(
                root.id,
                LocalTransform2D {
                    position,
                    rotation,
                    scale,
                },
            )
            .map_err(|e| failure(StatusCode::InvalidArgument, &e.to_string()))?;
            Ok(Some(NodeRootPlacement::D2(local)))
        }
        #[cfg(feature = "dimension-3d")]
        acacia_node::NodeDimension::D3 => {
            use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
            let pose = match placement {
                Some(NodeRootPlacement::D3(pose)) => pose,
                _ => acacia_node::load::local_transform_from_data(
                    root.id,
                    &root.transform_3d.clone().unwrap_or_default(),
                )
                .map_err(|e| failure(StatusCode::InvalidArgument, &e.to_string()))?,
            };
            let parent_pose = world
                .get_component::<GlobalTransform3D>(parent)
                .ok_or_else(|| {
                    failure(
                        StatusCode::ComponentNotFound,
                        "spawn parent has no 3D world pose",
                    )
                })?;
            let affine = glam::Affine3A::from_scale_rotation_translation(
                parent_pose.scale,
                parent_pose.rotation,
                parent_pose.position,
            );
            if !affine.is_finite() || affine.matrix3.determinant() == 0.0 {
                return Err(failure(
                    StatusCode::InvalidArgument,
                    "spawn parent world pose is singular",
                ));
            }
            let desired = glam::Affine3A::from_scale_rotation_translation(
                pose.scale,
                pose.rotation,
                pose.position,
            );
            let (scale, rotation, position) =
                (affine.inverse() * desired).to_scale_rotation_translation();
            let local = acacia_node::load::validate_root_transform_override(
                root.id,
                LocalTransform3D {
                    position,
                    rotation,
                    scale,
                },
            )
            .map_err(|e| failure(StatusCode::InvalidArgument, &e.to_string()))?;
            Ok(Some(NodeRootPlacement::D3(local)))
        }
        #[cfg(not(all(feature = "dimension-2d", feature = "dimension-3d")))]
        _ => Err(failure(
            StatusCode::DimensionMismatch,
            "spawn dimension package is unavailable",
        )),
    }
}

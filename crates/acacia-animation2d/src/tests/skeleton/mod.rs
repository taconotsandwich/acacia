use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Color, NodePose2D, SkinInfluence, SkinInfluences, Vector2};
use glam::Vec2;
use uuid::Uuid;

use crate::skeleton::{
    Attachment2D, BoneData2D, BoneInheritMode, BonePose2D, BoundingBoxAttachment2D, ClippingAttachment2D,
    IKConstraintData2D, MAX_CLIPPING_VERTICES_2D, MAX_SEQUENCE_FRAMES_2D, MeshAttachment2D, PathAttachment2D,
    PathConstraintData2D, PathPositionMode, PathRotateMode, PathSpacingMode, PhysicsConstraintData2D,
    PointAttachment2D, RegionAttachment2D, ResolvedAttachment2D, RuntimeSkinData2D, RuntimeSkinHandle2D,
    RuntimeSkinTable2D, SKELETON2D_FORMAT_VERSION, Skeleton2D, SkeletonValidationError, Skin2D, SlotBlendMode,
    SlotData2D, StoredSkeleton2D, StoredSkin2D, StoredSkinEntry2D, TransformConstraintData2D, UpdateOp2D,
    VertexVertices2D, decode_skeleton_2d, decode_skin_2d,
};
#[cfg(any(feature = "authoring", feature = "render"))]
use crate::skeleton::{encode_skeleton_2d, encode_skin_2d};

mod clipping;
mod constraints;
mod named_skin_path;
mod pose;

fn asset_id(n: u128) -> AssetId {
    AssetId::from_uuid(Uuid::from_u128(n))
}

fn sample_stored_skeleton() -> StoredSkeleton2D {
    let sprite_a = asset_id(101);
    let sprite_b = asset_id(102);
    let sprite_seq_0 = asset_id(103);
    let sprite_seq_1 = asset_id(104);
    let skel_id = asset_id(1);

    let influences = SkinInfluences::new(
        vec![2, 1, 1, 1],
        vec![
            SkinInfluence { joint: 1, weight: 0.75 },
            SkinInfluence { joint: 2, weight: 0.25 },
            SkinInfluence { joint: 1, weight: 1.0 },
            SkinInfluence { joint: 1, weight: 1.0 },
            SkinInfluence { joint: 1, weight: 1.0 },
        ],
    )
    .expect("valid SkinInfluences");

    StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "hero".to_owned(),
        bones: vec![
            BoneData2D {
                name: "root".to_owned(),
                parent: None,
                length: 0.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "torso".to_owned(),
                parent: Some(0),
                length: 40.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(0.0, 12.0), 0.1, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "arm_upper".to_owned(),
                parent: Some(1),
                length: 25.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::NoScaleOrReflection,
                skin_required: false,
            },
            BoneData2D {
                name: "arm_lower".to_owned(),
                parent: Some(2),
                length: 22.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "ik_target".to_owned(),
                parent: Some(0),
                length: 0.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::OnlyTranslation,
                skin_required: false,
            },
            BoneData2D {
                name: "cape_tip".to_owned(),
                parent: Some(1),
                length: 18.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::NoRotationOrReflection,
                skin_required: true,
            },
        ],
        slots: vec![
            SlotData2D {
                name: "clip_mask".to_owned(),
                bone: 1,
                attachment: Some("mask".to_owned()),
                color: Color::WHITE,
                dark_color: None,
                blend_mode: SlotBlendMode::Normal,
            },
            SlotData2D {
                name: "body".to_owned(),
                bone: 1,
                attachment: Some("torso_mesh".to_owned()),
                color: Color::WHITE,
                dark_color: Some(Color::BLACK),
                blend_mode: SlotBlendMode::Normal,
            },
            SlotData2D {
                name: "weapon".to_owned(),
                bone: 3,
                attachment: Some("bow".to_owned()),
                color: Color::WHITE,
                dark_color: None,
                blend_mode: SlotBlendMode::Additive,
            },
            SlotData2D {
                name: "cape_path".to_owned(),
                bone: 1,
                attachment: Some("spline".to_owned()),
                color: Color::WHITE,
                dark_color: None,
                blend_mode: SlotBlendMode::Normal,
            },
        ],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".to_owned(),
            skeleton: skel_id,
            bones: vec![5],
            ik_constraints: vec![0],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![0],
            entries: vec![
                StoredSkinEntry2D {
                    slot: 0,
                    name: "mask".to_owned(),
                    attachment: Attachment2D::Clipping(ClippingAttachment2D {
                        end_slot: Some(2),
                        vertices: VertexVertices2D::Local(vec![
                            Vector2::new(-20.0, -20.0),
                            Vector2::new(20.0, -20.0),
                            Vector2::new(20.0, 40.0),
                        ]),
                    }),
                },
                StoredSkinEntry2D {
                    slot: 1,
                    name: "torso_mesh".to_owned(),
                    attachment: Attachment2D::Mesh(MeshAttachment2D {
                        sprite: sprite_a,
                        uvs: vec![
                            Vector2::new(0.0, 0.0),
                            Vector2::new(1.0, 0.0),
                            Vector2::new(1.0, 1.0),
                            Vector2::new(0.0, 1.0),
                        ],
                        vertices: VertexVertices2D::Weighted {
                            influences,
                            bind_positions: vec![
                                Vector2::new(-10.0, 0.0),
                                Vector2::new(-5.0, 0.0),
                                Vector2::new(10.0, 0.0),
                                Vector2::new(10.0, 30.0),
                                Vector2::new(-10.0, 30.0),
                            ],
                        },
                        indices: vec![0, 1, 2, 0, 2, 3],
                        hull_vertex_count: 4,
                        color: Color::WHITE,
                        parent_mesh: None,
                        deform_inherit: true,
                        sequence_frames: vec![],
                    }),
                },
                StoredSkinEntry2D {
                    slot: 1,
                    name: "hurtbox".to_owned(),
                    attachment: Attachment2D::BoundingBox(BoundingBoxAttachment2D {
                        vertices: VertexVertices2D::Local(vec![
                            Vector2::new(-10.0, 0.0),
                            Vector2::new(10.0, 0.0),
                            Vector2::new(10.0, 30.0),
                        ]),
                    }),
                },
                StoredSkinEntry2D {
                    slot: 2,
                    name: "bow".to_owned(),
                    attachment: Attachment2D::Region(RegionAttachment2D {
                        sprite: sprite_b,
                        offset: Vector2::new(4.0, 0.0),
                        rotation: 0.0,
                        scale: Vector2::ONE,
                        size: Vector2::new(16.0, 48.0),
                        color: Color::WHITE,
                        sequence_frames: vec![sprite_seq_0, sprite_seq_1],
                    }),
                },
                StoredSkinEntry2D {
                    slot: 2,
                    name: "muzzle".to_owned(),
                    attachment: Attachment2D::Point(PointAttachment2D {
                        position: Vector2::new(18.0, 0.0),
                        rotation: 0.25,
                    }),
                },
                StoredSkinEntry2D {
                    slot: 3,
                    name: "spline".to_owned(),
                    attachment: Attachment2D::Path(PathAttachment2D {
                        vertices: VertexVertices2D::Local(vec![
                            Vector2::new(-5.0, 0.0),
                            Vector2::new(0.0, 0.0),
                            Vector2::new(5.0, 0.0),
                            Vector2::new(15.0, -5.0),
                            Vector2::new(20.0, -10.0),
                            Vector2::new(25.0, -15.0),
                        ]),
                        lengths: vec![22.5],
                        closed: false,
                        constant_speed: true,
                    }),
                },
            ],
        },
        ik_constraints: vec![IKConstraintData2D {
            name: "arm_ik".to_owned(),
            order: 1,
            skin_required: true,
            bones: vec![2, 3],
            target: 4,
            bend_direction: 1,
            compress: false,
            stretch: true,
            uniform: false,
            softness: 0.5,
            mix: 1.0,
        }],
        transform_constraints: vec![TransformConstraintData2D {
            name: "follow_torso".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![2],
            target: 1,
            offset: BonePose2D::IDENTITY,
            local: false,
            relative: true,
            mix_rotate: 0.5,
            mix_x: 0.5,
            mix_y: 0.5,
            mix_scale_x: 0.0,
            mix_scale_y: 0.0,
            mix_shear_y: 0.0,
        }],
        path_constraints: vec![PathConstraintData2D {
            name: "cape_curve".to_owned(),
            order: 2,
            skin_required: false,
            bones: vec![5],
            target_slot: 3,
            position_mode: PathPositionMode::Percent,
            spacing_mode: PathSpacingMode::Length,
            rotate_mode: PathRotateMode::Tangent,
            offset_rotation: 0.0,
            position: 0.5,
            spacing: 0.0,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
        }],
        physics_constraints: vec![PhysicsConstraintData2D {
            name: "cape_spring".to_owned(),
            order: 3,
            skin_required: true,
            bone: 5,
            inertia: 0.5,
            strength: 80.0,
            damping: 0.85,
            mass_inverse: 1.0,
            wind: 0.0,
            gravity: -9.81,
            mix: 1.0,
            limit: 500.0,
            x: 1.0,
            y: 1.0,
            rotate: 1.0,
            scale_x: 0.0,
            shear_x: 0.0,
            tx_global: false,
            ty_global: false,
            rotate_global: false,
            scale_x_global: false,
            shear_x_global: false,
            wind_global: true,
            gravity_global: true,
            mix_global: false,
        }],
        named_skins: vec![("iron_armor".to_owned(), asset_id(201))],
        named_clips: vec![("run".to_owned(), asset_id(302)), ("idle".to_owned(), asset_id(301))],
    }
}

#[cfg(any(feature = "authoring", feature = "render"))]
#[test]
fn skeleton_and_skin_round_trip_through_typed_payload_codec_and_track_dependencies() {
    let stored = sample_stored_skeleton();
    let encoded = encode_skeleton_2d(&stored).expect("valid skeleton encodes");
    let skeleton = decode_skeleton_2d(&encoded).expect("encoded skeleton decodes");

    assert_eq!(skeleton.name(), "hero");
    assert_eq!(skeleton.bones().len(), 6);
    assert_eq!(skeleton.slots().len(), 4);
    assert_eq!(skeleton.bone_index("arm_lower"), Some(3));
    assert_eq!(skeleton.bone_index("missing"), None);
    assert_eq!(skeleton.slot_index("weapon"), Some(2));
    assert_eq!(skeleton.ik_constraint_index("arm_ik"), Some(0));
    assert_eq!(skeleton.transform_constraint_index("follow_torso"), Some(0));
    assert_eq!(skeleton.path_constraint_index("cape_curve"), Some(0));
    assert_eq!(skeleton.physics_constraint_index("cape_spring"), Some(0));
    assert_eq!(skeleton.named_skin("iron_armor"), Some(asset_id(201)));
    assert_eq!(skeleton.named_clip("idle"), Some(asset_id(301)));
    assert_eq!(skeleton.named_clip("run"), Some(asset_id(302)));

    assert_eq!(
        skeleton.sprite_dependencies(),
        &[asset_id(101), asset_id(102), asset_id(103), asset_id(104)]
    );

    match skeleton.default_attachment(2, "bow") {
        Some(ResolvedAttachment2D::Region { sequence_frames, .. }) => {
            assert_eq!(sequence_frames.len(), 2);
        }
        other => panic!("expected resolved Region attachment, got {other:?}"),
    }

    assert!(decode_skin_2d(&encoded).is_err());

    let skin_bytes = encode_skin_2d(&stored.default_skin).expect("valid skin encodes");
    let skin = decode_skin_2d(&skin_bytes).expect("encoded skin decodes");
    assert_eq!(skin.name(), "default");
    assert_eq!(skin.entries().len(), 6);
    assert!(decode_skeleton_2d(&skin_bytes).is_err());
}

#[test]
fn update_plan_interleaves_constraints_in_order_and_re_sorts_descendants() {
    let stored = sample_stored_skeleton();
    let skeleton = Skeleton2D::from_stored(stored).expect("valid skeleton");
    let plan = skeleton.update_plan();

    let transform_pos = plan.iter().position(|&op| op == UpdateOp2D::Transform(0)).unwrap();
    let ik_pos = plan.iter().position(|&op| op == UpdateOp2D::IK(0)).unwrap();
    let path_pos = plan.iter().position(|&op| op == UpdateOp2D::Path(0)).unwrap();
    let physics_pos = plan.iter().position(|&op| op == UpdateOp2D::Physics(0)).unwrap();

    assert!(transform_pos < ik_pos);
    assert!(ik_pos < path_pos);
    assert!(path_pos < physics_pos);

    let between_transform_and_ik = &plan[(transform_pos + 1)..ik_pos];
    let updates_bone_3 = between_transform_and_ik.iter().any(|op| match *op {
        UpdateOp2D::Bone(3) => true,
        UpdateOp2D::BoneRange { start, end } => (start..end).contains(&3),
        _ => false,
    });
    assert!(updates_bone_3, "descendant bone 3 must refresh before IK reads it");
}

#[test]
fn runtime_skin_table_uses_generational_slots_and_composes_entries() {
    let skel_a = asset_id(1);
    let skel_b = asset_id(2);

    let armor_stored = StoredSkin2D {
        version: 0,
        name: "armor".to_owned(),
        skeleton: skel_a,
        bones: vec![1],
        ik_constraints: vec![0],
        transform_constraints: vec![],
        path_constraints: vec![],
        physics_constraints: vec![],
        entries: vec![StoredSkinEntry2D {
            slot: 1,
            name: "chest".to_owned(),
            attachment: Attachment2D::Point(PointAttachment2D {
                position: Vector2::new(1.0, 2.0),
                rotation: 0.0,
            }),
        }],
    };
    let weapon_stored = StoredSkin2D {
        version: 0,
        name: "weapon".to_owned(),
        skeleton: skel_a,
        bones: vec![2],
        ik_constraints: vec![],
        transform_constraints: vec![],
        path_constraints: vec![],
        physics_constraints: vec![1],
        entries: vec![StoredSkinEntry2D {
            slot: 2,
            name: "sword".to_owned(),
            attachment: Attachment2D::Point(PointAttachment2D {
                position: Vector2::new(10.0, 0.0),
                rotation: 0.5,
            }),
        }],
    };
    let foreign_stored = StoredSkin2D {
        skeleton: skel_b,
        ..weapon_stored.clone()
    };

    let armor = Skin2D::from_stored(&armor_stored, None).unwrap();
    let weapon = Skin2D::from_stored(&weapon_stored, None).unwrap();
    let foreign = Skin2D::from_stored(&foreign_stored, None).unwrap();

    let table = RuntimeSkinTable2D::new();
    assert!(table.get(RuntimeSkinHandle2D::INVALID).is_none());

    let handle = table.insert(RuntimeSkinData2D::new(skel_a)).expect("slot available");
    assert!(handle.is_valid());
    {
        table.add_skin(handle, &armor).unwrap();
        let snap = table.get(handle).unwrap();
        assert_eq!(snap.bones(), &[1]);
        assert!(snap.attachment(1, "chest").is_some());
        drop(snap);
        table.copy_slot_entry(handle, 2, "sword", &weapon).unwrap();
        assert_eq!(
            table.copy_slot_entry(handle, 2, "missing", &weapon),
            Err(crate::skeleton::RuntimeSkin2DError::SlotEntryNotFound)
        );
        assert_eq!(
            table.add_skin(handle, &foreign),
            Err(crate::skeleton::RuntimeSkin2DError::SkeletonMismatch)
        );
        assert!(table.remove_slot_entry(handle, 1, "chest").unwrap());
        assert!(!table.remove_slot_entry(handle, 1, "chest").unwrap());
        table.clear_skin(handle).unwrap();
        assert!(table.get(handle).unwrap().bones().is_empty());
    }

    assert!(table.remove(handle).is_some());
    assert!(table.get(handle).is_none(), "stale handle must fail after removal");
    assert!(table.remove(handle).is_none(), "double release must return None");
}

#[test]
fn validation_rejects_malformed_versions_hierarchy_indices_and_geometry() {
    let base = sample_stored_skeleton();

    let mut bad_version = base.clone();
    bad_version.version = 1;
    assert_eq!(
        Skeleton2D::from_stored(bad_version).unwrap_err(),
        SkeletonValidationError::UnsupportedVersion(1)
    );

    let mut empty_bones = base.clone();
    empty_bones.bones.clear();
    assert_eq!(
        Skeleton2D::from_stored(empty_bones).unwrap_err(),
        SkeletonValidationError::EmptyBones
    );

    let mut bad_parent = base.clone();
    bad_parent.bones[1].parent = Some(1);
    assert_eq!(
        Skeleton2D::from_stored(bad_parent).unwrap_err(),
        SkeletonValidationError::InvalidParentOrder { bone: 1, parent: 1 }
    );

    let mut bad_ik = base.clone();
    bad_ik.ik_constraints[0].bones = vec![1, 3];
    assert_eq!(
        Skeleton2D::from_stored(bad_ik).unwrap_err(),
        SkeletonValidationError::InvalidIKChain("arm_ik".to_owned())
    );

    let mut bad_weighted = base.clone();
    let mismatch_inf = SkinInfluences::new(
        vec![1, 1, 1],
        vec![
            SkinInfluence { joint: 0, weight: 1.0 },
            SkinInfluence { joint: 0, weight: 1.0 },
            SkinInfluence { joint: 0, weight: 1.0 },
        ],
    )
    .unwrap();
    bad_weighted.default_skin.entries[1].attachment = Attachment2D::Mesh(MeshAttachment2D {
        sprite: asset_id(101),
        uvs: vec![Vector2::ZERO; 3],
        vertices: VertexVertices2D::Weighted {
            influences: mismatch_inf,
            bind_positions: vec![Vector2::ZERO; 2], // length 2 != 3 influences
        },
        indices: vec![0, 1, 2],
        hull_vertex_count: 3,
        color: Color::WHITE,
        parent_mesh: None,
        deform_inherit: false,
        sequence_frames: vec![],
    });
    assert!(matches!(
        Skeleton2D::from_stored(bad_weighted).unwrap_err(),
        SkeletonValidationError::InvalidAttachmentGeometry { slot: 1, .. }
    ));

    let mut bad_path = base;
    bad_path.default_skin.entries[5].attachment = Attachment2D::Path(PathAttachment2D {
        vertices: VertexVertices2D::Local(vec![Vector2::ZERO; 5]),
        lengths: vec![1.0],
        closed: false,
        constant_speed: true,
    });
    assert!(matches!(
        Skeleton2D::from_stored(bad_path).unwrap_err(),
        SkeletonValidationError::InvalidAttachmentGeometry { slot: 3, .. }
    ));
}

#[test]
fn validation_rejects_oversized_or_repeated_constraint_bones_sequence_caps_and_dedups_sprites() {
    let base = sample_stored_skeleton();

    let mut dup_transform_bones = base.clone();
    dup_transform_bones.transform_constraints[0].bones = vec![2, 2];
    assert_eq!(
        Skeleton2D::from_stored(dup_transform_bones).unwrap_err(),
        SkeletonValidationError::InvalidConstraintBoneList("follow_torso".to_owned())
    );

    let mut oversized_transform_bones = base.clone();
    oversized_transform_bones.transform_constraints[0].bones = vec![0, 1, 2, 3, 4, 5, 0];
    assert_eq!(
        Skeleton2D::from_stored(oversized_transform_bones).unwrap_err(),
        SkeletonValidationError::InvalidConstraintBoneList("follow_torso".to_owned())
    );

    let mut dup_path_bones = base.clone();
    dup_path_bones.path_constraints[0].bones = vec![5, 5];
    assert_eq!(
        Skeleton2D::from_stored(dup_path_bones).unwrap_err(),
        SkeletonValidationError::InvalidConstraintBoneList("cape_curve".to_owned())
    );

    let mut oversized_path_bones = base.clone();
    oversized_path_bones.path_constraints[0].bones = vec![0, 1, 2, 3, 4, 5, 1];
    assert_eq!(
        Skeleton2D::from_stored(oversized_path_bones).unwrap_err(),
        SkeletonValidationError::InvalidConstraintBoneList("cape_curve".to_owned())
    );

    let mut oversized_region_seq = base.clone();
    oversized_region_seq.default_skin.entries[3].attachment = Attachment2D::Region(RegionAttachment2D {
        sprite: asset_id(102),
        offset: Vector2::ZERO,
        rotation: 0.0,
        scale: Vector2::ONE,
        size: Vector2::ONE,
        color: Color::WHITE,
        sequence_frames: vec![asset_id(103); MAX_SEQUENCE_FRAMES_2D + 1],
    });
    assert!(matches!(
        Skeleton2D::from_stored(oversized_region_seq).unwrap_err(),
        SkeletonValidationError::InvalidAttachmentGeometry { slot: 2, .. }
    ));

    let mut oversized_mesh_seq = base.clone();
    oversized_mesh_seq.default_skin.entries[1].attachment = Attachment2D::Mesh(MeshAttachment2D {
        sprite: asset_id(101),
        uvs: vec![Vector2::ZERO; 3],
        vertices: VertexVertices2D::Local(vec![Vector2::ZERO, Vector2::UNIT_X, Vector2::UNIT_Y]),
        indices: vec![0, 1, 2],
        hull_vertex_count: 3,
        color: Color::WHITE,
        parent_mesh: None,
        deform_inherit: false,
        sequence_frames: vec![asset_id(103); MAX_SEQUENCE_FRAMES_2D + 1],
    });
    assert!(matches!(
        Skeleton2D::from_stored(oversized_mesh_seq).unwrap_err(),
        SkeletonValidationError::InvalidAttachmentGeometry { slot: 1, .. }
    ));

    let dup_sprites_skin = Skin2D::from_stored(
        &StoredSkin2D {
            version: 0,
            name: "dup_sprites".to_owned(),
            skeleton: asset_id(1),
            bones: vec![],
            ik_constraints: vec![],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![],
            entries: vec![
                StoredSkinEntry2D {
                    slot: 0,
                    name: "a".to_owned(),
                    attachment: Attachment2D::Region(RegionAttachment2D {
                        sprite: asset_id(300),
                        offset: Vector2::ZERO,
                        rotation: 0.0,
                        scale: Vector2::ONE,
                        size: Vector2::ONE,
                        color: Color::WHITE,
                        sequence_frames: vec![asset_id(100), asset_id(300), asset_id(200)],
                    }),
                },
                StoredSkinEntry2D {
                    slot: 1,
                    name: "b".to_owned(),
                    attachment: Attachment2D::Region(RegionAttachment2D {
                        sprite: asset_id(200),
                        offset: Vector2::ZERO,
                        rotation: 0.0,
                        scale: Vector2::ONE,
                        size: Vector2::ONE,
                        color: Color::WHITE,
                        sequence_frames: vec![asset_id(100)],
                    }),
                },
            ],
        },
        None,
    )
    .unwrap();
    assert_eq!(
        dup_sprites_skin.sprite_dependencies(),
        &[asset_id(100), asset_id(200), asset_id(300)]
    );

    // Child before direct parent ([3, 2]) and grandchild before ancestor ([3, 1]) are refused,
    // while independent sibling branches ([5, 2], both children of 1) are accepted.
    let mut child_before_parent = base.clone();
    child_before_parent.transform_constraints[0].bones = vec![3, 2];
    assert_eq!(
        Skeleton2D::from_stored(child_before_parent).unwrap_err(),
        SkeletonValidationError::InvalidConstraintBoneList("follow_torso".to_owned())
    );

    let mut grandchild_before_ancestor = base.clone();
    grandchild_before_ancestor.transform_constraints[0].bones = vec![3, 1];
    assert_eq!(
        Skeleton2D::from_stored(grandchild_before_ancestor).unwrap_err(),
        SkeletonValidationError::InvalidConstraintBoneList("follow_torso".to_owned())
    );

    let mut siblings_reverse = base.clone();
    siblings_reverse.path_constraints[0].bones = vec![5, 2];
    assert!(Skeleton2D::from_stored(siblings_reverse).is_ok());

    // A 40-bone chain in ancestor-first order is accepted in one linear pass,
    // while placing an ancestor after a deep descendant is refused.
    let mut long_chain = StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "long_chain".to_owned(),
        bones: (0..=40u16)
            .map(|i| BoneData2D {
                name: format!("b{i}"),
                parent: i.checked_sub(1),
                length: 5.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            })
            .collect(),
        slots: vec![],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".to_owned(),
            skeleton: asset_id(90),
            bones: vec![],
            ik_constraints: vec![],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![],
            entries: vec![],
        },
        ik_constraints: vec![],
        transform_constraints: vec![TransformConstraintData2D {
            name: "chain_40".to_owned(),
            order: 0,
            skin_required: false,
            bones: (1..=40u16).collect(),
            target: 0,
            offset: BonePose2D::IDENTITY,
            local: false,
            relative: false,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
            mix_scale_x: 0.0,
            mix_scale_y: 0.0,
            mix_shear_y: 0.0,
        }],
        path_constraints: vec![],
        physics_constraints: vec![],
        named_skins: vec![],
        named_clips: vec![],
    };
    assert!(Skeleton2D::from_stored(long_chain.clone()).is_ok());

    let mut bad_order: Vec<u16> = (2..=40u16).collect();
    bad_order.push(1);
    long_chain.transform_constraints[0].bones = bad_order;
    assert_eq!(
        Skeleton2D::from_stored(long_chain).unwrap_err(),
        SkeletonValidationError::InvalidConstraintBoneList("chain_40".to_owned())
    );

    // Clipping polygon exceeding MAX_CLIPPING_VERTICES_2D is refused.
    let mut oversized_clip = base;
    let ring: Vec<Vec2> = (0..=MAX_CLIPPING_VERTICES_2D)
        .map(|i| {
            let a = (i as f32) * core::f32::consts::TAU / ((MAX_CLIPPING_VERTICES_2D + 1) as f32);
            Vec2::from_angle(a) * 10.0
        })
        .collect();
    oversized_clip.default_skin.entries[0].attachment = Attachment2D::Clipping(ClippingAttachment2D {
        end_slot: Some(2),
        vertices: VertexVertices2D::Local(ring.to_script()),
    });
    assert!(matches!(
        Skeleton2D::from_stored(oversized_clip).unwrap_err(),
        SkeletonValidationError::InvalidAttachmentGeometry { slot: 0, .. }
    ));
}

#[cfg(feature = "render")]
#[test]
fn skeleton_and_skin_loaders_register_sprite_dependencies() {
    use crate::skeleton::{Skeleton2DLoader, Skin2DLoader};
    use acacia_loader::loader::{AssetLoader, LoadContext};

    let stored = sample_stored_skeleton();
    let skel_bytes = encode_skeleton_2d(&stored).unwrap();
    let mut skel_ctx = LoadContext::new(asset_id(1));
    let loaded_skel = Skeleton2DLoader.load(&skel_bytes, &mut skel_ctx).unwrap();
    assert_eq!(loaded_skel.bones().len(), 6);
    for id in [asset_id(101), asset_id(102), asset_id(103), asset_id(104)] {
        assert!(skel_ctx.dependencies.contains(&id));
    }

    let skin_bytes = encode_skin_2d(&stored.default_skin).unwrap();
    let mut skin_ctx = LoadContext::new(asset_id(2));
    let loaded_skin = Skin2DLoader.load(&skin_bytes, &mut skin_ctx).unwrap();
    assert_eq!(loaded_skin.entries().len(), 6);
    for id in [asset_id(101), asset_id(102), asset_id(103), asset_id(104)] {
        assert!(skin_ctx.dependencies.contains(&id));
    }
}

#[test]
fn allows_distinct_constraint_tables_to_share_a_name_while_rejecting_same_table_duplicates() {
    let mut stored = sample_stored_skeleton();
    stored.physics_constraints[0].name = stored.transform_constraints[0].name.clone();
    Skeleton2D::from_stored(stored.clone()).expect("transform and physics constraints may share a name");

    let mut same_table_dup = stored;
    let extra = same_table_dup.physics_constraints[0].clone();
    same_table_dup.physics_constraints.push(extra.clone());
    assert_eq!(
        Skeleton2D::from_stored(same_table_dup).unwrap_err(),
        SkeletonValidationError::DuplicateConstraintName(extra.name)
    );
}

#[test]
fn path_constraint_solves_reverse_hierarchy_bone_chain_and_weighted_path_control_bones() {
    use crate::skeleton::{
        SkeletonConstraintContext2D, SkeletonConstraintState2D, SkeletonPose2D, evaluate_pose_with_constraints,
    };
    use acacia_core::{SkinInfluence, SkinInfluences};

    let skel = Skeleton2D::from_stored(StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "reverse_weighted_path".to_owned(),
        bones: vec![
            BoneData2D {
                name: "root".to_owned(),
                parent: None,
                length: 0.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "b1".to_owned(),
                parent: Some(0),
                length: 10.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "b2".to_owned(),
                parent: Some(1),
                length: 10.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(10.0, 0.0), 0.0, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "b3".to_owned(),
                parent: Some(2),
                length: 10.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(10.0, 0.0), 0.0, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "ctrl_start".to_owned(),
                parent: Some(0),
                length: 0.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(0.0, 50.0), 0.0, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "ctrl_end".to_owned(),
                parent: Some(0),
                length: 0.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(30.0, 50.0), 0.0, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
        ],
        slots: vec![SlotData2D {
            name: "path_slot".to_owned(),
            bone: 0,
            attachment: Some("guide".to_owned()),
            color: Color::WHITE,
            dark_color: None,
            blend_mode: SlotBlendMode::Normal,
        }],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".to_owned(),
            skeleton: asset_id(99),
            bones: vec![],
            ik_constraints: vec![],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![],
            entries: vec![StoredSkinEntry2D {
                slot: 0,
                name: "guide".to_owned(),
                attachment: Attachment2D::Path(PathAttachment2D {
                    vertices: VertexVertices2D::Weighted {
                        influences: SkinInfluences::new(
                            vec![1; 6],
                            vec![
                                SkinInfluence { joint: 4, weight: 1.0 },
                                SkinInfluence { joint: 4, weight: 1.0 },
                                SkinInfluence { joint: 4, weight: 1.0 },
                                SkinInfluence { joint: 5, weight: 1.0 },
                                SkinInfluence { joint: 5, weight: 1.0 },
                                SkinInfluence { joint: 5, weight: 1.0 },
                            ],
                        )
                        .unwrap(),
                        bind_positions: vec![
                            Vector2::new(-5.0, 0.0),
                            Vector2::new(0.0, 0.0),
                            Vector2::new(10.0, 0.0),
                            Vector2::new(-10.0, 0.0),
                            Vector2::new(0.0, 0.0),
                            Vector2::new(5.0, 0.0),
                        ],
                    },
                    lengths: vec![30.0],
                    closed: false,
                    constant_speed: true,
                }),
            }],
        },
        ik_constraints: vec![],
        transform_constraints: vec![],
        path_constraints: vec![PathConstraintData2D {
            name: "reverse_leg".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![3, 2, 1],
            target_slot: 0,
            position_mode: PathPositionMode::Fixed,
            spacing_mode: PathSpacingMode::Length,
            rotate_mode: PathRotateMode::Tangent,
            offset_rotation: 0.0,
            position: 0.0,
            spacing: 0.0,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
        }],
        physics_constraints: vec![],
        named_skins: vec![],
        named_clips: vec![],
    })
    .expect("tip-to-root path bone chain must validate");

    let mut pose = SkeletonPose2D::new(&skel);
    pose.set_bone_local_pose(
        4,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(0.0, 80.0), 0.0, Vector2::ONE),
            Vector2::ZERO,
        ),
    );
    pose.set_bone_local_pose(
        5,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(30.0, 80.0), 0.0, Vector2::ONE),
            Vector2::ZERO,
        ),
    );
    let mut state = SkeletonConstraintState2D::new(&skel);
    evaluate_pose_with_constraints(&skel, &mut pose, &mut state, &SkeletonConstraintContext2D::default());

    for (bone, expected) in [
        (3, Vec2::new(0.0, 80.0)),
        (2, Vec2::new(10.0, 80.0)),
        (1, Vec2::new(20.0, 80.0)),
    ] {
        let actual = pose.bone_world_affine(bone).unwrap().translation;
        assert!(
            (actual - expected).length() <= 1e-2,
            "bone {bone}: expected {expected:?}, got {actual:?}"
        );
    }
}

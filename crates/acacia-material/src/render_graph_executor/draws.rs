use super::*;

impl MaterialRenderGraphExecutor {
    #[expect(
        clippy::too_many_arguments,
        reason = "internal draw helper forwards validated renderer-list state"
    )]
    pub(super) fn draw_builtin_list(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        res: &RenderResources<'_>,
        commands: &[DrawCommand],
        instance_table: Option<&InstanceTable>,
        culling_mask: Option<u32>,
        culling_results: Option<&CullingResults>,
        sort_criteria: RenderSortCriteria,
        camera_pos: Vec3,
        target: TargetFormats,
        override_state: Option<RenderStateBlock>,
        camera_bg: &BindGroup,
        lit_light_bg: Option<&BindGroup>,
        table_bg: &BindGroup,
        required_pass: MaterialPassMask,
    ) {
        let mut indices: Vec<usize> = commands
            .iter()
            .enumerate()
            .filter(|(_, cmd)| {
                matches_culling_filter(
                    instance_table,
                    cmd.slot,
                    cmd.entity_index,
                    culling_mask,
                    culling_results,
                )
            })
            .map(|(idx, _)| idx)
            .collect();
        if indices.is_empty() {
            return;
        }
        sort_indices(&mut indices, sort_criteria, camera_pos, |idx| {
            (commands[idx].sort_key.0, commands[idx].bounds_center)
        });
        let Some(unlit_res) = world.get_resource::<UnlitPipelineRes>() else {
            return;
        };

        let pass = ctx.pass();
        for idx in indices {
            let cmd = &commands[idx];
            if cmd.pipeline_override.is_some() {
                continue;
            }
            let Some(mat_bg_id) = cmd.material_bind_group_for(required_pass) else {
                continue;
            };
            let Ok(mat_bg) = res.bind_groups.get_group(mat_bg_id) else {
                continue;
            };
            let Some(pipeline) = self.resolve_builtin_pipeline(
                world,
                res,
                cmd.pipeline_kind,
                &cmd.shader,
                cmd.alpha_mode,
                cmd.double_sided,
                target,
                PrimitiveTopology::TriangleList,
                override_state,
            ) else {
                continue;
            };
            let scene_bg = if cmd.pipeline_kind == MaterialPipelineKind::Unlit {
                &unlit_res.empty_bg
            } else {
                let Some(light_bg) = lit_light_bg else {
                    continue;
                };
                light_bg
            };
            let Ok(vb) = res.buffers.get(cmd.vertex_buffer()) else {
                continue;
            };
            let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
                continue;
            };
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, camera_bg, &[]);
            pass.set_bind_group(1, scene_bg, &[]);
            pass.set_bind_group(2, table_bg, &[]);
            pass.set_bind_group(3, mat_bg, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), IndexFormat::Uint32);
            pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, cmd.instance_range());
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "internal draw helper forwards validated renderer-list state"
    )]
    pub(super) fn draw_authored_list(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        res: &RenderResources<'_>,
        commands: &[AuthoredDrawCommand],
        pass_tag: &MaterialPassTag,
        instance_table: Option<&InstanceTable>,
        culling_mask: Option<u32>,
        culling_results: Option<&CullingResults>,
        sort_criteria: RenderSortCriteria,
        camera_pos: Vec3,
        target: TargetFormats,
        override_state: Option<RenderStateBlock>,
        camera_bg: &BindGroup,
        lit_light_bg: Option<&BindGroup>,
        table_bg: &BindGroup,
        globals: &PassGlobals,
    ) {
        let Some(light_bg) = lit_light_bg else {
            return;
        };
        let Some(authored_store) = world.get_resource::<AuthoredMaterialStore>() else {
            return;
        };
        let Some(authored_gpu) = world.get_resource::<AuthoredMaterialGpuStore>() else {
            return;
        };
        let object_materials = world.get_resource::<ObjectMaterialStore>();

        let mut indices: Vec<usize> = commands
            .iter()
            .enumerate()
            .filter(|(_, cmd)| {
                cmd.tag == *pass_tag
                    && matches_culling_filter(
                        instance_table,
                        cmd.slot,
                        cmd.entity.index(),
                        culling_mask,
                        culling_results,
                    )
            })
            .map(|(idx, _)| idx)
            .collect();
        if indices.is_empty() {
            return;
        }
        sort_indices(&mut indices, sort_criteria, camera_pos, |idx| {
            (commands[idx].sort_key.0, commands[idx].bounds_center)
        });

        let pass = ctx.pass();
        for idx in indices {
            let cmd = &commands[idx];
            let Some(asset) = authored_store.get(cmd.material_id) else {
                continue;
            };
            let Some((material_layout_id, _)) = authored_gpu.shader_gpu_info(cmd.material_id) else {
                continue;
            };
            let mat_bg = if globals.is_empty() {
                res.bind_groups.get_group(cmd.material_bind_group).ok().cloned()
            } else {
                let object = object_materials
                    .as_deref()
                    .and_then(|store| store.authored_values(cmd.entity, cmd.material_id));
                resolve_authored_bind_group(
                    world,
                    res,
                    cmd.material_id,
                    asset,
                    material_layout_id,
                    globals,
                    object,
                    None,
                    None,
                )
            };
            let Some(mat_bg) = mat_bg else {
                continue;
            };
            let Ok(vb) = res.buffers.get(cmd.vertex_buffer()) else {
                continue;
            };
            let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
                continue;
            };
            pass.set_bind_group(0, camera_bg, &[]);
            pass.set_bind_group(1, light_bg, &[]);
            pass.set_bind_group(2, table_bg, &[]);
            pass.set_bind_group(3, &mat_bg, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), IndexFormat::Uint32);
            for (pass_index, pass_desc) in asset.shader.render.explicit_passes().into_iter().flatten().enumerate() {
                if pass_desc.tag != *pass_tag {
                    continue;
                }
                let Some(pipeline) = self.resolve_authored_pipeline(
                    world,
                    res,
                    asset,
                    pass_index as u32,
                    pass_desc,
                    material_layout_id,
                    false,
                    target,
                    PrimitiveTopology::TriangleList,
                    override_state,
                ) else {
                    continue;
                };
                pass.set_pipeline(&pipeline);
                pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, cmd.instance_range());
            }
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "internal override-material helper forwards validated renderer-list state"
    )]
    pub(super) fn draw_candidates_with_override_material(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        res: &RenderResources<'_>,
        candidates: &[GeometryCandidate],
        override_material: MaterialId,
        pass_index: u32,
        override_state: Option<RenderStateBlock>,
        target: TargetFormats,
        camera_bg: &BindGroup,
        lit_light_bg: Option<&BindGroup>,
        table_bg: &BindGroup,
        globals: &PassGlobals,
    ) {
        if let Some(authored_store) = world.get_resource::<AuthoredMaterialStore>()
            && let Some(asset) = authored_store.get(override_material)
        {
            let Some(light_bg) = lit_light_bg else {
                return;
            };
            let Some(authored_gpu) = world.get_resource::<AuthoredMaterialGpuStore>() else {
                return;
            };
            let Some((material_layout_id, _)) = authored_gpu.shader_gpu_info(override_material) else {
                return;
            };
            let Some(pass_desc) = authored_pass(asset, pass_index) else {
                return;
            };
            let Some(pipeline) = self.resolve_authored_pipeline(
                world,
                res,
                asset,
                pass_index,
                pass_desc,
                material_layout_id,
                false,
                target,
                PrimitiveTopology::TriangleList,
                override_state,
            ) else {
                return;
            };
            let Some(mat_bg) = resolve_authored_bind_group(
                world,
                res,
                override_material,
                asset,
                material_layout_id,
                globals,
                None,
                None,
                None,
            ) else {
                return;
            };
            let pass = ctx.pass();
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, camera_bg, &[]);
            pass.set_bind_group(1, light_bg, &[]);
            pass.set_bind_group(2, table_bg, &[]);
            pass.set_bind_group(3, &mat_bg, &[]);
            for geom in candidates {
                let Ok(vb) = res.buffers.get(geom.vertex_buffer) else {
                    continue;
                };
                let Ok(ib) = res.buffers.get(geom.index_buffer) else {
                    continue;
                };
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.set_index_buffer(ib.slice(..), IndexFormat::Uint32);
                pass.draw_indexed(0..geom.index_count, 0, geom.instance_range.clone());
            }
            return;
        }

        let Some(material_store) = world.get_resource::<MaterialStore>() else {
            return;
        };
        let Some(material) = material_store.material(override_material) else {
            return;
        };
        let pass_info = material.pass_info();
        let Some(pipeline) = self.resolve_builtin_pipeline(
            world,
            res,
            pass_info.pipeline,
            &crate::draw::DrawShader::Builtin,
            pass_info.alpha_mode,
            material.double_sided(),
            target,
            PrimitiveTopology::TriangleList,
            override_state,
        ) else {
            return;
        };
        let Some(mat_bg) = resolve_builtin_bind_group(world, res, override_material, material) else {
            return;
        };
        let Some(unlit_res) = world.get_resource::<UnlitPipelineRes>() else {
            return;
        };
        let Ok(model_layout) = res.bind_groups.get_layout(unlit_res.model_bg_layout) else {
            return;
        };
        let Some(instance_binding) = resolve_override_instance_binding(world, res, candidates, model_layout, table_bg)
        else {
            return;
        };
        let group2 = match &instance_binding {
            OverrideInstanceBinding::Live(bg) => *bg,
            OverrideInstanceBinding::Stripped { bind_group, .. } => bind_group,
        };
        let scene_bg = if pass_info.pipeline == MaterialPipelineKind::Unlit {
            &unlit_res.empty_bg
        } else {
            let Some(light_bg) = lit_light_bg else {
                return;
            };
            light_bg
        };
        let pass = ctx.pass();
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, camera_bg, &[]);
        pass.set_bind_group(1, scene_bg, &[]);
        pass.set_bind_group(2, group2, &[]);
        pass.set_bind_group(3, &mat_bg, &[]);
        for (idx, geom) in candidates.iter().enumerate() {
            let instance_range = match &instance_binding {
                OverrideInstanceBinding::Live(_) => geom.instance_range.clone(),
                OverrideInstanceBinding::Stripped { ranges, .. } => {
                    let range = ranges[idx].clone();
                    if range.is_empty() {
                        continue;
                    }
                    range
                }
            };
            let Ok(vb) = res.buffers.get(geom.vertex_buffer) else {
                continue;
            };
            let Ok(ib) = res.buffers.get(geom.index_buffer) else {
                continue;
            };
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), IndexFormat::Uint32);
            pass.draw_indexed(0..geom.index_count, 0, instance_range);
        }
    }
}

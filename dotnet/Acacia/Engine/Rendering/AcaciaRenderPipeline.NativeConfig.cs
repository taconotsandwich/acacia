#nullable enable
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

public abstract partial class AcaciaRendererAsset {

    private static int FindFeatureIndex(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        AcaciaRenderFeatureId featureId)
    {
        for (int i = 0; i < features.Count; i++)
        {
            if (features[i].Feature.FeatureId == featureId)
                return i;
        }
        return -1;
    }

    private void ValidateFeatureDependencies(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        var availableSlots = new HashSet<PipelineSlot>
        {
            new(PipelineSlotKind.Buffer, "light_buffer"),
        };

        foreach (var item in features)
        {
            var feature = item.Feature;
            if (!feature.enabled)
                continue;

            foreach (var requiredSlot in GetRequiredSlots(feature.FeatureId))
            {
                if (availableSlots.Contains(requiredSlot))
                    continue;

                diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP109",
                    $"Feature '{feature.FeatureId}' requires missing slot '{FormatSlot(requiredSlot)}'."));
            }

            foreach (var producedSlot in GetProducedSlots(feature.FeatureId))
                availableSlots.Add(producedSlot);
        }
    }

    internal static bool IsKnownFeatureId(AcaciaRenderFeatureId featureId) =>
        featureId.Value switch
        {
            AcaciaRenderFeatureIdValues.ShadowCsm => true,
            AcaciaRenderFeatureIdValues.LightClusters => true,
            AcaciaRenderFeatureIdValues.OpaqueUnlit => true,
            AcaciaRenderFeatureIdValues.Transparent => true,
            AcaciaRenderFeatureIdValues.GBuffer => true,
            AcaciaRenderFeatureIdValues.DepthCopy => true,
            AcaciaRenderFeatureIdValues.Decals => true,
            AcaciaRenderFeatureIdValues.Ssao => true,
            AcaciaRenderFeatureIdValues.Volumetric => true,
            AcaciaRenderFeatureIdValues.ContactShadows => true,
            AcaciaRenderFeatureIdValues.DeferredLighting => true,
            AcaciaRenderFeatureIdValues.Subsurface => true,
            AcaciaRenderFeatureIdValues.Sky => true,
            AcaciaRenderFeatureIdValues.HizBuild => true,
            AcaciaRenderFeatureIdValues.Ssr => true,
            AcaciaRenderFeatureIdValues.DepthOfField => true,
            AcaciaRenderFeatureIdValues.MotionBlur => true,
            AcaciaRenderFeatureIdValues.TemporalAntiAliasing => true,
            AcaciaRenderFeatureIdValues.Bloom => true,
            AcaciaRenderFeatureIdValues.ColorGrading => true,
            AcaciaRenderFeatureIdValues.AntiAliasing => true,
            AcaciaRenderFeatureIdValues.Tonemap => true,
            AcaciaRenderFeatureIdValues.Sprites => true,
            AcaciaRenderFeatureIdValues.WorldSprites => true,
            AcaciaRenderFeatureIdValues.UiOverlay => true,
            AcaciaRenderFeatureIdValues.UiScreenCamera => true,
            AcaciaRenderFeatureIdValues.UiWorldSpace => true,
            AcaciaRenderFeatureIdValues.Composite => true,
            AcaciaRenderFeatureIdValues.GpuCull => true,
            AcaciaRenderFeatureIdValues.IndirectDraw => true,
            AcaciaRenderFeatureIdValues.SkinnedMeshes => true,
            _ => false,
        };

    internal static bool IsNativeBackedFeatureId(AcaciaRenderFeatureId featureId) =>
        featureId.Value switch
        {
            AcaciaRenderFeatureIdValues.ShadowCsm => true,
            AcaciaRenderFeatureIdValues.LightClusters => true,
            AcaciaRenderFeatureIdValues.OpaqueUnlit => true,
            AcaciaRenderFeatureIdValues.Transparent => true,
            AcaciaRenderFeatureIdValues.GBuffer => true,
            AcaciaRenderFeatureIdValues.DepthCopy => true,
            AcaciaRenderFeatureIdValues.Decals => true,
            AcaciaRenderFeatureIdValues.Ssao => true,
            AcaciaRenderFeatureIdValues.Volumetric => true,
            AcaciaRenderFeatureIdValues.ContactShadows => true,
            AcaciaRenderFeatureIdValues.DeferredLighting => true,
            AcaciaRenderFeatureIdValues.Subsurface => true,
            AcaciaRenderFeatureIdValues.Sky => true,
            AcaciaRenderFeatureIdValues.DepthOfField => true,
            AcaciaRenderFeatureIdValues.MotionBlur => true,
            AcaciaRenderFeatureIdValues.TemporalAntiAliasing => true,
            AcaciaRenderFeatureIdValues.Bloom => true,
            AcaciaRenderFeatureIdValues.ColorGrading => true,
            AcaciaRenderFeatureIdValues.AntiAliasing => true,
            AcaciaRenderFeatureIdValues.Tonemap => true,
            AcaciaRenderFeatureIdValues.Sprites => true,
            AcaciaRenderFeatureIdValues.WorldSprites => true,
            AcaciaRenderFeatureIdValues.UiOverlay => true,
            AcaciaRenderFeatureIdValues.UiScreenCamera => true,
            AcaciaRenderFeatureIdValues.UiWorldSpace => true,
            AcaciaRenderFeatureIdValues.Composite => true,
            AcaciaRenderFeatureIdValues.IndirectDraw => true,
            _ => false,
        };

    private IReadOnlyList<PipelineSlot> GetRequiredSlots(AcaciaRenderFeatureId featureId)
    {
        if (IsRenderer2D && featureId.Value == AcaciaRenderFeatureIdValues.UiWorldSpace)
            return new[] { new PipelineSlot(PipelineSlotKind.Color, "ldr") };
        if (IsRenderer2D && featureId.Value == AcaciaRenderFeatureIdValues.UiOverlay)
        {
            return new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "swapchain"),
            };
        }

        return featureId.Value switch
        {
            AcaciaRenderFeatureIdValues.DepthCopy => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "emissive"),
            },
            AcaciaRenderFeatureIdValues.LightClusters => new[]
            {
                new PipelineSlot(PipelineSlotKind.Buffer, "light_buffer"),
            },
            AcaciaRenderFeatureIdValues.Transparent => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.WorldSprites => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.Decals => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "depth_linear"),
                new PipelineSlot(PipelineSlotKind.Color, "albedo"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
            },
            AcaciaRenderFeatureIdValues.Ssao or AcaciaRenderFeatureIdValues.ContactShadows => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "depth_linear"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
            },
            AcaciaRenderFeatureIdValues.DeferredLighting => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "albedo"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
                new PipelineSlot(PipelineSlotKind.Color, "metallic_roughness"),
                new PipelineSlot(PipelineSlotKind.Color, "emissive"),
                new PipelineSlot(PipelineSlotKind.Buffer, "light_buffer"),
            },
            AcaciaRenderFeatureIdValues.Volumetric => new[]
            {
                new PipelineSlot(PipelineSlotKind.Buffer, "light_buffer"),
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.Sky => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.HizBuild => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "depth_linear"),
            },
            AcaciaRenderFeatureIdValues.Ssr => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
                new PipelineSlot(PipelineSlotKind.Color, "depth_linear"),
                new PipelineSlot(PipelineSlotKind.Color, "metallic_roughness"),
            },
            AcaciaRenderFeatureIdValues.Subsurface or AcaciaRenderFeatureIdValues.DepthOfField or AcaciaRenderFeatureIdValues.MotionBlur => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.TemporalAntiAliasing => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.Bloom => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
            },
            AcaciaRenderFeatureIdValues.ColorGrading => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
            },
            AcaciaRenderFeatureIdValues.Tonemap => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
            },
            AcaciaRenderFeatureIdValues.AntiAliasing => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
            },
            AcaciaRenderFeatureIdValues.UiOverlay => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
            },
            AcaciaRenderFeatureIdValues.UiScreenCamera => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.UiWorldSpace => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.Composite => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
            },
            _ => Array.Empty<PipelineSlot>(),
        };
    }

    private IReadOnlyList<PipelineSlot> GetProducedSlots(AcaciaRenderFeatureId featureId)
    {
        if (IsRenderer2D && featureId.Value == AcaciaRenderFeatureIdValues.UiOverlay)
        {
            return new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "swapchain"),
            };
        }

        return featureId.Value switch
        {
            AcaciaRenderFeatureIdValues.ShadowCsm => new[]
            {
                new PipelineSlot(PipelineSlotKind.Depth, "shadow_atlas"),
            },
            AcaciaRenderFeatureIdValues.OpaqueUnlit => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.Transparent => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
            },
            AcaciaRenderFeatureIdValues.LightClusters => new[]
            {
                new PipelineSlot(PipelineSlotKind.Buffer, "light_cluster_params"),
                new PipelineSlot(PipelineSlotKind.Buffer, "light_clusters"),
                new PipelineSlot(PipelineSlotKind.Buffer, "light_cluster_indices"),
            },
            AcaciaRenderFeatureIdValues.GBuffer => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "albedo"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
                new PipelineSlot(PipelineSlotKind.Color, "metallic_roughness"),
                new PipelineSlot(PipelineSlotKind.Color, "emissive"),
                new PipelineSlot(PipelineSlotKind.Color, "model"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.DepthCopy => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "depth_linear"),
            },
            AcaciaRenderFeatureIdValues.Decals => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "albedo"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
                new PipelineSlot(PipelineSlotKind.Color, "metallic_roughness"),
            },
            AcaciaRenderFeatureIdValues.Ssao => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ao_blurred"),
            },
            AcaciaRenderFeatureIdValues.ContactShadows => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "contact_shadow_mask"),
            },
            AcaciaRenderFeatureIdValues.DeferredLighting => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
            },
            AcaciaRenderFeatureIdValues.Volumetric => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
            },
            AcaciaRenderFeatureIdValues.Sky => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
            },
            AcaciaRenderFeatureIdValues.HizBuild => new[]
            {
                new PipelineSlot(PipelineSlotKind.Buffer, "hiz_pyramid"),
            },
            AcaciaRenderFeatureIdValues.Ssr => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ssr_result"),
            },
            AcaciaRenderFeatureIdValues.TemporalAntiAliasing => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "temporal_hdr"),
            },
            AcaciaRenderFeatureIdValues.Bloom => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "bloomed_hdr"),
                new PipelineSlot(PipelineSlotKind.Color, "bloom_result"),
            },
            AcaciaRenderFeatureIdValues.ColorGrading => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "color_graded_hdr"),
            },
            AcaciaRenderFeatureIdValues.Tonemap => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
            },
            AcaciaRenderFeatureIdValues.WorldSprites => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
            },
            AcaciaRenderFeatureIdValues.Sprites => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
                new PipelineSlot(PipelineSlotKind.Color, "sprite_normal"),
            },
            AcaciaRenderFeatureIdValues.AntiAliasing => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "anti_aliased_ldr"),
            },
            AcaciaRenderFeatureIdValues.UiOverlay => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
            },
            AcaciaRenderFeatureIdValues.UiScreenCamera => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
            },
            AcaciaRenderFeatureIdValues.UiWorldSpace => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
            },
            AcaciaRenderFeatureIdValues.Composite => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "swapchain"),
            },
            AcaciaRenderFeatureIdValues.GpuCull => new[]
            {
                new PipelineSlot(PipelineSlotKind.Buffer, "instance_data"),
                new PipelineSlot(PipelineSlotKind.Buffer, "indirect_args"),
                new PipelineSlot(PipelineSlotKind.Buffer, "visible_instances"),
            },
            AcaciaRenderFeatureIdValues.IndirectDraw => new[]
            {
                new PipelineSlot(PipelineSlotKind.Buffer, "indirect_draw_args"),
            },
            _ => Array.Empty<PipelineSlot>(),
        };
    }

    private static string FormatSlot(PipelineSlot slot) =>
        slot.Kind switch
        {
            PipelineSlotKind.Color => $"color:{slot.Name}",
            PipelineSlotKind.Depth => $"depth:{slot.Name}",
            PipelineSlotKind.Buffer => $"buffer:{slot.Name}",
            _ => slot.Name,
        };

    internal byte[] ToPipelineConfigPayload()
    {
        var config = new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["type"] = RendererAssetTypeName,
        };
        AddRendererSpecificConfig(config);

        var features = new List<object>();
        foreach (var feature in GetFeatureDescriptors())
        {
            if (!IsNativeBackedFeatureId(feature.Id))
            {
                if (feature.Enabled)
                    throw new InvalidOperationException(
                        $"Renderer feature '{feature.Id}' is unsupported.");
                continue;
            }

            var settings = new Dictionary<string, object>(StringComparer.Ordinal);
            foreach (AcaciaRenderFeatureSetting setting in feature.Settings)
                settings.Add(setting.Key, setting.Value);

            features.Add(new Dictionary<string, object>(StringComparer.Ordinal)
            {
                ["id"] = feature.Id.Value,
                ["enabled"] = feature.Enabled,
                ["settings"] = settings,
            });
        }
        config["features"] = features;
        return BinaryValueWriter.EncodeTable(config);
    }

    protected virtual void AddRendererSpecificConfig(Dictionary<string, object> config)
    {
    }

    protected static void AddDefaultFeature(
        List<object> features,
        string id,
        IReadOnlyDictionary<string, object>? settings = null)
    {
        features.Add(new Dictionary<string, object>(StringComparer.Ordinal)
        {
            ["id"] = id,
            ["enabled"] = true,
            ["settings"] = settings ?? new Dictionary<string, object>(StringComparer.Ordinal),
        });
    }

    protected static IReadOnlyDictionary<string, object> FeatureSettings(
        params (string Key, object Value)[] entries)
    {
        var settings = new Dictionary<string, object>(StringComparer.Ordinal);
        foreach ((string key, object value) in entries)
            settings.Add(key, value);
        return settings;
    }

    public void ApplyToNative() =>
        AcaciaRenderPipeline.ApplyRenderer(this);

}

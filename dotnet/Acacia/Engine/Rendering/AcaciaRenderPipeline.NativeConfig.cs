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
            AcaciaRenderFeatureIdValues.ForwardPlusLighting => true,
            AcaciaRenderFeatureIdValues.OpaqueUnlit => true,
            AcaciaRenderFeatureIdValues.Transparent => true,
            AcaciaRenderFeatureIdValues.GBuffer => true,
            AcaciaRenderFeatureIdValues.DepthCopy => true,
            AcaciaRenderFeatureIdValues.Decals => true,
            AcaciaRenderFeatureIdValues.Ssao => true,
            AcaciaRenderFeatureIdValues.DeferredLighting => true,
            AcaciaRenderFeatureIdValues.Skybox => true,
            AcaciaRenderFeatureIdValues.HizBuild => true,
            AcaciaRenderFeatureIdValues.Ssr => true,
            AcaciaRenderFeatureIdValues.Bloom => true,
            AcaciaRenderFeatureIdValues.ColorGrading => true,
            AcaciaRenderFeatureIdValues.AntiAliasing => true,
            AcaciaRenderFeatureIdValues.Tonemap => true,
            AcaciaRenderFeatureIdValues.Render2D => true,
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
            AcaciaRenderFeatureIdValues.ForwardPlusLighting => true,
            AcaciaRenderFeatureIdValues.OpaqueUnlit => true,
            AcaciaRenderFeatureIdValues.Transparent => true,
            AcaciaRenderFeatureIdValues.GBuffer => true,
            AcaciaRenderFeatureIdValues.DepthCopy => true,
            AcaciaRenderFeatureIdValues.Decals => true,
            AcaciaRenderFeatureIdValues.Ssao => true,
            AcaciaRenderFeatureIdValues.DeferredLighting => true,
            AcaciaRenderFeatureIdValues.Skybox => true,
            AcaciaRenderFeatureIdValues.Bloom => true,
            AcaciaRenderFeatureIdValues.ColorGrading => true,
            AcaciaRenderFeatureIdValues.AntiAliasing => true,
            AcaciaRenderFeatureIdValues.Tonemap => true,
            AcaciaRenderFeatureIdValues.Render2D => true,
            AcaciaRenderFeatureIdValues.UiOverlay => true,
            AcaciaRenderFeatureIdValues.UiScreenCamera => true,
            AcaciaRenderFeatureIdValues.UiWorldSpace => true,
            AcaciaRenderFeatureIdValues.Composite => true,
            AcaciaRenderFeatureIdValues.IndirectDraw => true,
            _ => false,
        };

    private IReadOnlyList<PipelineSlot> GetRequiredSlots(AcaciaRenderFeatureId featureId)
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
            AcaciaRenderFeatureIdValues.DepthCopy => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "emissive"),
            },
            AcaciaRenderFeatureIdValues.ForwardPlusLighting => new[]
            {
                new PipelineSlot(PipelineSlotKind.Buffer, "light_buffer"),
            },
            AcaciaRenderFeatureIdValues.Transparent => new[]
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
            AcaciaRenderFeatureIdValues.Ssao => new[]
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
            AcaciaRenderFeatureIdValues.Skybox => new[]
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
            AcaciaRenderFeatureIdValues.ForwardPlusLighting => new[]
            {
                new PipelineSlot(PipelineSlotKind.Buffer, "forward_plus_params"),
                new PipelineSlot(PipelineSlotKind.Buffer, "forward_plus_clusters"),
                new PipelineSlot(PipelineSlotKind.Buffer, "forward_plus_light_indices"),
            },
            AcaciaRenderFeatureIdValues.GBuffer => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "albedo"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
                new PipelineSlot(PipelineSlotKind.Color, "metallic_roughness"),
                new PipelineSlot(PipelineSlotKind.Color, "emissive"),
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
            AcaciaRenderFeatureIdValues.DeferredLighting => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
            },
            AcaciaRenderFeatureIdValues.Skybox => new[]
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
            AcaciaRenderFeatureIdValues.Render2D => new[]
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
            ["render_target"] = RenderTargetSettings(),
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

    protected Dictionary<string, object> RenderTargetSettings() =>
        new(StringComparer.Ordinal)
        {
            ["render_scale"] = render_scale,
            ["hdr_format"] = ToConfigString(hdr_format),
            ["ldr_format"] = ToConfigString(ldr_format),
            ["depth_format"] = ToConfigString(depth_format),
            ["sample_count"] = sample_count,
        };

    private static string ToConfigString(AcaciaHdrRenderTargetFormat format) =>
        format switch
        {
            AcaciaHdrRenderTargetFormat.Rgba16Float => "rgba16_float",
            AcaciaHdrRenderTargetFormat.Rgba32Float => "rgba32_float",
            AcaciaHdrRenderTargetFormat.Rg11B10Ufloat => "rg11b10_ufloat",
            _ => throw new InvalidOperationException($"Unsupported HDR render target format '{format}'."),
        };

    private static string ToConfigString(AcaciaLdrRenderTargetFormat format) =>
        format switch
        {
            AcaciaLdrRenderTargetFormat.Rgba8UnormSrgb => "rgba8_unorm_srgb",
            AcaciaLdrRenderTargetFormat.Bgra8UnormSrgb => "bgra8_unorm_srgb",
            AcaciaLdrRenderTargetFormat.Rgba8Unorm => "rgba8_unorm",
            AcaciaLdrRenderTargetFormat.Bgra8Unorm => "bgra8_unorm",
            _ => throw new InvalidOperationException($"Unsupported LDR render target format '{format}'."),
        };

    private static string ToConfigString(AcaciaDepthRenderTargetFormat format) =>
        format switch
        {
            AcaciaDepthRenderTargetFormat.Depth32Float => "depth32_float",
            AcaciaDepthRenderTargetFormat.Depth24Plus => "depth24_plus",
            AcaciaDepthRenderTargetFormat.Depth24PlusStencil8 => "depth24_plus_stencil8",
            _ => throw new InvalidOperationException($"Unsupported depth render target format '{format}'."),
        };

}

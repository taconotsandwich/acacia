#nullable enable
using System.Globalization;
using System.Text;

namespace Acacia.Engine;

public sealed class AcaciaSkyboxFeature : AcaciaRenderer3DFeatureAsset
{
    [SerializeField]
    [Group("Cubemap Faces")]
    [InspectorName("Face +X")]
    [InspectorOrder(10)]
    internal string face_px = "";
    [SerializeField]
    [InspectorName("Face -X")]
    [InspectorOrder(11)]
    internal string face_nx = "";
    [SerializeField]
    [InspectorName("Face +Y")]
    [InspectorOrder(12)]
    internal string face_py = "";
    [SerializeField]
    [InspectorName("Face -Y")]
    [InspectorOrder(13)]
    internal string face_ny = "";
    [SerializeField]
    [InspectorName("Face +Z")]
    [InspectorOrder(14)]
    internal string face_pz = "";
    [SerializeField]
    [InspectorName("Face -Z")]
    [InspectorOrder(15)]
    internal string face_nz = "";
    [SerializeField]
    [Group("Appearance")]
    [InspectorName("Intensity")]
    [InspectorOrder(20)]
    [EndGroup]
    internal float intensity = 1.0f;

    public string FacePx { get => face_px; set => face_px = value; }
    public string FaceNx { get => face_nx; set => face_nx = value; }
    public string FacePy { get => face_py; set => face_py = value; }
    public string FaceNy { get => face_ny; set => face_ny = value; }
    public string FacePz { get => face_pz; set => face_pz = value; }
    public string FaceNz { get => face_nz; set => face_nz = value; }
    public float Intensity { get => intensity; set => intensity = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Skybox;
    public override string DisplayName => "Skybox";

    private (string Key, string Value)[] Faces => new[]
    {
        (nameof(face_px), FacePx),
        (nameof(face_nx), FaceNx),
        (nameof(face_py), FacePy),
        (nameof(face_ny), FaceNy),
        (nameof(face_pz), FacePz),
        (nameof(face_nz), FaceNz),
    };

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings()
    {
        var settings = new List<AcaciaRenderFeatureSetting>
        {
            Setting(nameof(intensity), Intensity),
        };
        // Faces are all-or-none on the native side; a fully unset cubemap
        // keeps the skybox disabled, so emit no face settings at all then.
        if (Faces.Any(face => !string.IsNullOrEmpty(face.Value)))
        {
            foreach (var (key, value) in Faces)
                settings.Add(Setting(key, value ?? ""));
        }
        return settings;
    }

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Intensity) || Intensity < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(intensity), "must be finite and non-negative.");

        var faces = Faces;
        if (faces.Any(face => !string.IsNullOrEmpty(face.Value)))
        {
            foreach (var (key, value) in faces)
            {
                if (string.IsNullOrEmpty(value))
                    AddInvalidSetting(assetId, diagnostics, key, "all six cubemap faces must be set when any face is set.");
            }
        }
    }
}

internal sealed class AcaciaHizFeature : AcaciaRenderer3DFeatureAsset
{
    [SerializeField]
    [Group("Hi-Z")]
    [InspectorName("Max Mip Levels")]
    [InspectorOrder(10)]
    [EndGroup]
    internal int max_mip_levels = 10;

    public int MaxMipLevels { get => max_mip_levels; set => max_mip_levels = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.HizBuild;
    public override string DisplayName => "Hi-Z Build";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(max_mip_levels), MaxMipLevels),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxMipLevels < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(max_mip_levels), "must be at least 1.");
    }
}

public sealed class AcaciaTonemapFeature : AcaciaRendererFeatureAsset
{
    [SerializeField]
    [Group("Tonemap")]
    [InspectorName("Exposure")]
    [InspectorOrder(10)]
    internal float exposure = 1.0f;
    [SerializeField]
    [InspectorName("Contrast")]
    [InspectorOrder(11)]
    [EndGroup]
    internal float contrast = 1.0f;

    public float Exposure { get => exposure; set => exposure = value; }
    public float Contrast { get => contrast; set => contrast = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Tonemap;
    public override string DisplayName => "Tonemap";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(exposure), Exposure),
            Setting(nameof(contrast), Contrast),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (!IsFinite(Exposure) || Exposure < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(exposure), "must be finite and non-negative.");
        if (!IsFinite(Contrast) || Contrast < 0.0f)
            AddInvalidSetting(assetId, diagnostics, nameof(contrast), "must be finite and non-negative.");
    }
}

public sealed class AcaciaRender2DFeature : AcaciaRenderer2DFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Render2D;
    public override string DisplayName => "2D Renderer";
}

public sealed class AcaciaUiOverlayFeature : AcaciaRendererFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.UiOverlay;
    public override string DisplayName => "UI Overlay";
}

public sealed class AcaciaUiScreenCameraFeature : AcaciaRendererFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.UiScreenCamera;
    public override string DisplayName => "UI Screen Camera";
}

public sealed class AcaciaUiWorldSpaceFeature : AcaciaRendererFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.UiWorldSpace;
    public override string DisplayName => "UI World Space";
}

public sealed class AcaciaCompositeFeature : AcaciaRendererFeatureAsset
{
    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.Composite;
    public override string DisplayName => "Composite";
}

internal sealed class AcaciaGpuCullFeature : AcaciaRenderer3DFeatureAsset
{
    [SerializeField]
    [Group("GPU Culling")]
    [InspectorName("Max Instances")]
    [InspectorOrder(10)]
    internal int max_instances = 100000;
    [SerializeField]
    [InspectorName("Occlusion Culling")]
    [InspectorOrder(11)]
    [EndGroup]
    internal bool occlusion_culling = true;

    public int MaxInstances { get => max_instances; set => max_instances = value; }
    public bool OcclusionCulling { get => occlusion_culling; set => occlusion_culling = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.GpuCull;
    public override string DisplayName => "GPU Culling";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(max_instances), MaxInstances),
            Setting(nameof(occlusion_culling), OcclusionCulling),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxInstances < 0)
            AddInvalidSetting(assetId, diagnostics, nameof(max_instances), "must be non-negative.");
    }
}

public sealed class AcaciaIndirectDrawFeature : AcaciaRenderer3DFeatureAsset
{
    [SerializeField]
    [Group("Indirect Draw")]
    [InspectorName("Max Draws")]
    [InspectorOrder(10)]
    internal int max_draws = 100000;
    [SerializeField]
    [InspectorName("Compact Draws")]
    [InspectorOrder(11)]
    [EndGroup]
    internal bool compact_draws = true;

    public int MaxDraws { get => max_draws; set => max_draws = value; }
    public bool CompactDraws { get => compact_draws; set => compact_draws = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.IndirectDraw;
    public override string DisplayName => "Indirect Draw";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(max_draws), MaxDraws),
            Setting(nameof(compact_draws), CompactDraws),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxDraws < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(max_draws), "must be at least 1.");
    }
}

/// <summary>Skinned mesh draw path control. Disabled by default because skinned meshes render through the normal mesh passes.</summary>
internal sealed class AcaciaSkinnedMeshFeature : AcaciaRenderer3DFeatureAsset
{
    public AcaciaSkinnedMeshFeature()
    {
        enabled = false;
    }

    [SerializeField]
    [Group("Skinning")]
    [InspectorName("Max Bones Per Mesh")]
    [InspectorOrder(10)]
    internal int max_bones_per_mesh = 256;
    [SerializeField]
    [InspectorName("GPU Skinning")]
    [InspectorOrder(11)]
    [EndGroup]
    internal bool gpu_skinning = true;

    public int MaxBonesPerMesh { get => max_bones_per_mesh; set => max_bones_per_mesh = value; }
    public bool GpuSkinning { get => gpu_skinning; set => gpu_skinning = value; }

    public override AcaciaRenderFeatureId FeatureId => AcaciaRenderFeatureIds.SkinnedMeshes;
    public override string DisplayName => "Skinned Meshes";

    internal override IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        new[]
        {
            Setting(nameof(max_bones_per_mesh), MaxBonesPerMesh),
            Setting(nameof(gpu_skinning), GpuSkinning),
        };

    public override void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        if (MaxBonesPerMesh < 1)
            AddInvalidSetting(assetId, diagnostics, nameof(max_bones_per_mesh), "must be at least 1.");
    }
}

/// <summary>Runtime access to the native Acacia render pipeline feature list.</summary>
public static class AcaciaRenderPipeline
{
    private delegate int FeatureStringReader(int index, IntPtr outBuffer, int bufferLength);

    public static int FeatureCount => NativeMethods.acacia_render_pipeline_get_feature_count();

    public static void ApplyRenderer(AcaciaRendererAsset renderer)
    {
        ArgumentNullException.ThrowIfNull(renderer);
        var errors = renderer.Validate()
            .Where(diagnostic => diagnostic.Severity == AcaciaRenderPipelineDiagnosticSeverity.Error)
            .ToArray();
        if (errors.Length > 0)
        {
            var message = string.Join(
                Environment.NewLine,
                errors.Select(error => $"{error.Code}: {error.Message}"));
            throw new InvalidOperationException($"Renderer asset is invalid:{Environment.NewLine}{message}");
        }

        ApplyConfigPayload(renderer.ToPipelineConfigPayload());
    }

    /// <summary>
    /// Merge the authored renderer asset additively into the plugin-assembled
    /// runtime pipeline (validating, then layering authored features on top of
    /// the live baseline) instead of replacing it wholesale.
    /// </summary>
    public static void ApplyRendererAdditive(AcaciaRendererAsset renderer)
    {
        ArgumentNullException.ThrowIfNull(renderer);
        var errors = renderer.ValidateForAdditiveMerge()
            .Where(diagnostic => diagnostic.Severity == AcaciaRenderPipelineDiagnosticSeverity.Error)
            .ToArray();
        if (errors.Length > 0)
        {
            var message = string.Join(
                Environment.NewLine,
                errors.Select(error => $"{error.Code}: {error.Message}"));
            throw new InvalidOperationException($"Renderer asset is invalid:{Environment.NewLine}{message}");
        }

        ApplyConfigPayloadAdditive(renderer.ToPipelineConfigPayload());
    }

    /// <summary>
    /// Apply the project's configured camera renderer asset additively on top
    /// of the plugin-built pipeline. A clean no-op when the project has no
    /// renderer configured for the requested source; a loud failure when one is
    /// configured but cannot be loaded or merged. Invoked once at startup by the runtime.
    /// </summary>
    public static void ApplyProjectSettings(AcaciaRenderSourceKind sourceKind)
    {
        var renderer = TryLoadProjectCameraRenderer(sourceKind);
        if (renderer is null)
            return;
        ApplyRendererAdditive(renderer);
    }

    public static void ApplyDefaultForward(bool includeUi = true) =>
        ApplyConfigPayload(AcaciaRenderer3DAsset.CreateForwardDefaultConfigPayload(includeUi));

    public static void ApplyDefaultForwardPlus(bool includeUi = true) =>
        ApplyConfigPayload(AcaciaRenderer3DAsset.CreateForwardPlusDefaultConfigPayload(includeUi));

    public static void ApplyDefaultDeferred(bool includeUi = true) =>
        ApplyConfigPayload(AcaciaRenderer3DAsset.CreateDeferredDefaultConfigPayload(includeUi));

    public static void ApplyDefault2D(bool includeUi = true) =>
        ApplyConfigPayload(AcaciaRenderer2DAsset.CreateDefaultConfigPayload(includeUi));

    public static AcaciaRendererAsset LoadProjectCameraRenderer(AcaciaRenderSourceKind sourceKind)
    {
        var renderer = TryLoadProjectCameraRenderer(sourceKind);
        if (renderer is null)
            throw new InvalidOperationException(
                $"Project render pipeline has no default {sourceKind} renderer assigned.");
        return renderer;
    }

    /// <summary>
    /// Load the project's configured renderer asset, or <c>null</c> when the
    /// project has no default renderer assigned. Throws when a renderer is
    /// configured but cannot be loaded -- the startup merge surfaces that as a
    /// hard failure rather than a silent skip.
    /// </summary>
    public static AcaciaRendererAsset? TryLoadProjectCameraRenderer(AcaciaRenderSourceKind sourceKind)
    {
        var settings = ProjectSettings.Get<AcaciaRenderPipelineAsset>();
        return sourceKind switch
        {
            AcaciaRenderSourceKind.Camera3D => LoadProjectCameraRenderer(
                settings.DefaultCamera3DRenderer,
                sourceKind),
            AcaciaRenderSourceKind.Camera2D => LoadProjectCameraRenderer(
                settings.DefaultCamera2DRenderer,
                sourceKind),
            _ => throw new ArgumentOutOfRangeException(nameof(sourceKind), sourceKind, null),
        };
    }

    private static AcaciaRendererAsset? LoadProjectCameraRenderer<T>(
        AssetRef<T> rendererRef,
        AcaciaRenderSourceKind sourceKind) where T : AcaciaRendererAsset
    {
        if (rendererRef.IsEmpty)
            return null;

        using var handle = Assets.Load(rendererRef);
        if (!handle.IsLoaded)
        {
            var error = handle.Error ?? "Unknown asset load failure.";
            throw new InvalidOperationException(
                $"Project render pipeline {sourceKind} renderer '{rendererRef}' failed to load: {error}");
        }

        return handle.Asset;
    }

    internal static void ApplyConfigPayload(byte[] configPayload)
    {
        ArgumentNullException.ThrowIfNull(configPayload);
        if (configPayload.Length == 0)
            throw new ArgumentException("Render pipeline config payload cannot be empty.", nameof(configPayload));

        unsafe
        {
            fixed (byte* ptr = configPayload)
            {
                var status = NativeMethods.acacia_render_pipeline_apply_config(
                    (IntPtr)ptr,
                    configPayload.Length);
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe("Failed to apply render pipeline config", status));
                }
            }
        }
    }

    internal static void ApplyConfigPayloadAdditive(byte[] configPayload)
    {
        ArgumentNullException.ThrowIfNull(configPayload);
        if (configPayload.Length == 0)
            throw new ArgumentException("Render pipeline config payload cannot be empty.", nameof(configPayload));

        unsafe
        {
            fixed (byte* ptr = configPayload)
            {
                var status = NativeMethods.acacia_render_pipeline_apply_config_additive(
                    (IntPtr)ptr,
                    configPayload.Length);
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe(
                            "Failed to merge authored render pipeline config", status));
                }
            }
        }
    }

    public static AcaciaRenderPipelineFeatureInfo? GetFeature(int index)
    {
        if (index < 0 || index >= FeatureCount)
            return null;

        var id = ReadFeatureString(index, NativeMethods.acacia_render_pipeline_get_feature_id);
        var name = ReadFeatureString(index, NativeMethods.acacia_render_pipeline_get_feature_name);
        if (id == null || name == null)
            return null;

        var enabled = RuntimeReferenceGuards.ReadBoolByte(
            NativeMethods.acacia_render_pipeline_get_feature_enabled(index),
            nameof(AcaciaRenderPipelineFeatureInfo.Enabled));
        return new AcaciaRenderPipelineFeatureInfo(index, new AcaciaRenderFeatureId(id), name, enabled);
    }

    public static IReadOnlyList<AcaciaRenderPipelineFeatureInfo> GetFeatures()
    {
        int count = FeatureCount;
        var result = new List<AcaciaRenderPipelineFeatureInfo>(count);
        for (int i = 0; i < count; i++)
        {
            var info = GetFeature(i);
            if (info.HasValue)
                result.Add(info.Value);
        }
        return result;
    }

    public static void SetFeatureEnabled(AcaciaRenderFeatureId id, bool enabled)
    {
        if (id.IsEmpty)
            throw new ArgumentException("Render feature ID cannot be empty.", nameof(id));

        var bytes = RuntimeReferenceGuards.GetUtf8Bytes(id.Value, nameof(id));
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                var status = NativeMethods.acacia_render_pipeline_set_feature_enabled(
                    (IntPtr)ptr,
                    bytes.Length,
                    enabled ? (byte)1 : (byte)0);
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"Failed to set render feature '{id}'", status));
                }
            }
        }
    }

    private static string? ReadFeatureString(int index, FeatureStringReader reader)
    {
        int required = reader(index, IntPtr.Zero, 0);
        if (required == 0)
            return null;
        if (required < 0)
            required = -required;

        var bytes = new byte[required];
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                int written = reader(index, (IntPtr)ptr, bytes.Length);
                if (written <= 0)
                    return null;
                return RuntimeReferenceGuards.GetUtf8String(bytes.AsSpan(0, written));
            }
        }
    }
}

#nullable enable
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
using Acacia.Engine.Rendering2D;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
using Acacia.Engine.Rendering3D;
#endif

namespace Acacia.Engine.Rendering;

/// <summary>Runtime access to the native Acacia render pipeline feature list.</summary>
internal static class AcaciaRenderPipeline
{
    private delegate int FeatureStringReader(int index, IntPtr outBuffer, int bufferLength);

    public static int FeatureCount => NativeMethods.acacia_render_pipeline_get_feature_count();

    /// <summary>
    /// The index of the <see cref="AcaciaRenderPipelineAsset.QualityLevels"/> entry set for the cameras, or null
    /// while automatic selection picks the highest level the device's capabilities meet, and the asset's own
    /// settings when it meets none. Setting it draws at that level from the start of the next frame; setting
    /// null returns to automatic selection.
    /// </summary>
    public static int? QualityLevel
    {
        get
        {
            int level = NativeMethods.acacia_render_pipeline_get_quality_level();
            return level < 0 ? null : level;
        }
        set
        {
            if (value is < 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "QualityLevel cannot be negative.");
            var status = NativeMethods.acacia_render_pipeline_set_quality_level(value ?? -1);
            if (status != StatusCode.Ok)
            {
                throw new InvalidOperationException(
                    NativeErrors.Describe(
                        $"Failed to set the render quality level to {value?.ToString() ?? "automatic"}",
                        status
                    )
                );
            }
        }
    }

    public static void ApplyRenderer(AcaciaRendererAsset renderer)
    {
        ArgumentNullException.ThrowIfNull(renderer);
        var errors = renderer
            .Validate()
            .Where(diagnostic => diagnostic.Severity == AcaciaRenderPipelineDiagnosticSeverity.Error)
            .ToArray();
        if (errors.Length > 0)
        {
            var message = string.Join(
                System.Environment.NewLine,
                errors.Select(error => $"{error.Code}: {error.Message}")
            );
            throw new InvalidOperationException($"Renderer asset is invalid:{System.Environment.NewLine}{message}");
        }

        ApplyConfigPayload(renderer.ToPipelineConfigPayload());
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
    public static void ApplyDefaultForward3D(bool includeUI = true) =>
        ApplyConfigPayload(AcaciaRenderer3DAsset.CreateForwardDefaultConfigPayload(includeUI));

    public static void ApplyDefaultForwardPlus3D(bool includeUI = true) =>
        ApplyConfigPayload(AcaciaRenderer3DAsset.CreateForwardPlusDefaultConfigPayload(includeUI));

    public static void ApplyDefaultDeferred3D(bool includeUI = true) =>
        ApplyConfigPayload(AcaciaRenderer3DAsset.CreateDeferredDefaultConfigPayload(includeUI));
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
    public static void ApplyDefault2D(bool includeUI = true) =>
        ApplyConfigPayload(AcaciaRenderer2DAsset.CreateDefaultConfigPayload(includeUI));
#endif

    public static AcaciaRendererAsset LoadProjectCameraRenderer(CameraSourceKind sourceKind)
    {
        var renderer = TryLoadProjectCameraRenderer(sourceKind);
        if (renderer is null)
            throw new InvalidOperationException(
                $"Project render pipeline has no default {sourceKind} renderer assigned."
            );
        return renderer;
    }

    /// <summary>
    /// Load the project's configured renderer asset, or <c>null</c> when the
    /// project has no default renderer assigned. Throws when a renderer is
    /// configured but cannot be loaded -- the startup merge surfaces that as a
    /// hard failure rather than a silent skip.
    /// </summary>
    public static AcaciaRendererAsset? TryLoadProjectCameraRenderer(CameraSourceKind sourceKind)
    {
        var settings = ProjectSettings.Get<AcaciaRenderPipelineAsset>();
        return sourceKind switch
        {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
            CameraSourceKind.Camera3D => LoadProjectCameraRenderer(settings.DefaultCameraRenderer3D, sourceKind),
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
            CameraSourceKind.Camera2D => LoadProjectCameraRenderer(settings.DefaultCameraRenderer2D, sourceKind),
#endif
            _ => throw new ArgumentOutOfRangeException(nameof(sourceKind), sourceKind, null),
        };
    }

    private static AcaciaRendererAsset? LoadProjectCameraRenderer<T>(
        AssetRef<T> rendererRef,
        CameraSourceKind sourceKind
    )
        where T : AcaciaRendererAsset
    {
        if (rendererRef.IsEmpty)
            return null;

        using var handle = Assets.Load(rendererRef);
        if (!handle.IsLoaded)
        {
            var error = handle.Error ?? "Unknown asset load failure.";
            throw new InvalidOperationException(
                $"Project render pipeline {sourceKind} renderer '{rendererRef}' failed to load: {error}"
            );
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
                var status = NativeMethods.acacia_render_pipeline_apply_config((IntPtr)ptr, configPayload.Length);
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe("Failed to apply render pipeline config", status)
                    );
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
            nameof(AcaciaRenderPipelineFeatureInfo.Enabled)
        );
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
                    enabled ? (byte)1 : (byte)0
                );
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"Failed to set render feature '{id}'", status)
                    );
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

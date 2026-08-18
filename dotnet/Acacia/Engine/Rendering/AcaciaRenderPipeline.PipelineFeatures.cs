#nullable enable
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
using Acacia.Engine.Rendering2D;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
using Acacia.Engine.Rendering3D;
#endif

namespace Acacia.Engine.Rendering;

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

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
    public static void ApplyDefaultForward3D(bool includeUi = true) =>
        ApplyConfigPayload(AcaciaRendererAsset3D.CreateForwardDefaultConfigPayload(includeUi));

    public static void ApplyDefaultForwardPlus3D(bool includeUi = true) =>
        ApplyConfigPayload(AcaciaRendererAsset3D.CreateForwardPlusDefaultConfigPayload(includeUi));

    public static void ApplyDefaultDeferred3D(bool includeUi = true) =>
        ApplyConfigPayload(AcaciaRendererAsset3D.CreateDeferredDefaultConfigPayload(includeUi));
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
    public static void ApplyDefault2D(bool includeUi = true) =>
        ApplyConfigPayload(AcaciaRendererAsset2D.CreateDefaultConfigPayload(includeUi));
#endif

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
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
            AcaciaRenderSourceKind.Camera3D => LoadProjectCameraRenderer(
                settings.DefaultCameraRenderer3D,
                sourceKind),
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
            AcaciaRenderSourceKind.Camera2D => LoadProjectCameraRenderer(
                settings.DefaultCameraRenderer2D,
                sourceKind),
#endif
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

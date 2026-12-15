#nullable enable

using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

/// <summary>Renderer asset containing the ordered render-feature list.</summary>
[IgnoreUnknownKeys]
public abstract partial class AcaciaRendererAsset : AcaciaDataAsset
{
    private enum PipelineSlotKind
    {
        Color,
        Depth,
        Buffer,
    }

    private readonly record struct PipelineSlot(PipelineSlotKind Kind, string Name);

    /// <summary>Ordered asset ID list of <see cref="AcaciaRendererFeatureAsset"/> entries.</summary>
    [SerializeField]
    [Group("Features")]
    [InspectorName("Feature Assets")]
    [InspectorOrder(20)]
    [EndGroup]
    internal string[] feature_assets = Array.Empty<string>();

    protected abstract string RendererAssetTypeName { get; }
    protected abstract IReadOnlyList<AcaciaRenderFeatureId> RequiredFeatureIds { get; }
    protected virtual bool IsRenderer2D => false;

    public IReadOnlyList<AssetRef<AcaciaRendererFeatureAsset>> FeatureAssets
    {
        get
        {
            var featureAssetIds = feature_assets ?? Array.Empty<string>();
            var result = new List<AssetRef<AcaciaRendererFeatureAsset>>(featureAssetIds.Length);
            foreach (var assetId in featureAssetIds)
            {
                if (AssetRef<AcaciaRendererFeatureAsset>.TryParse(assetId, out var asset))
                    result.Add(asset);
                else
                    result.Add(AssetRef<AcaciaRendererFeatureAsset>.Empty);
            }
            return result;
        }
    }

    public void SetFeatureAssets(params AssetRef<AcaciaRendererFeatureAsset>[] features)
    {
        ArgumentNullException.ThrowIfNull(features);
        feature_assets = features.Select(feature => feature.IsEmpty ? "" : feature.Id.ToString()).ToArray();
    }

    public void ClearFeatureAssets() => feature_assets = Array.Empty<string>();

    internal IReadOnlyList<AcaciaRenderFeatureDescriptor> GetFeatureDescriptors() => LoadFeatureAssetDescriptors();

    public IReadOnlyList<AcaciaRenderPipelineDiagnostic> Validate()
    {
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        var loadedFeatures = LoadFeatureAssetsForValidation(diagnostics);
        ValidateRendererSettings(diagnostics);
        ValidateFeatureSettings(loadedFeatures, diagnostics);
        ValidateFeatureIds(loadedFeatures, diagnostics);
        ValidateFeatureDomain(loadedFeatures, diagnostics);
        ValidateRequiredFeatures(loadedFeatures, diagnostics);
        ValidatePathFeatureOrder(loadedFeatures, diagnostics);
        ValidateFeatureDependencies(loadedFeatures, diagnostics);
        return diagnostics;
    }

    /// <summary>
    /// Validate the asset for the additive startup merge, where it is layered onto
    /// the plugin-assembled baseline rather than defining the whole pipeline.
    /// </summary>
    /// <remarks>
    /// Only the checks that hold for a partial, additive asset run here: the path
    /// being a known one, and each authored feature being self-valid (settings +
    /// supported id). The self-completeness checks that
    /// <see cref="Validate"/> applies for a full-replace asset are intentionally
    /// skipped -- in additive mode the baseline supplies the path-required passes
    /// (e.g. gbuffer, deferred_lighting) and owns the overall feature ordering, so
    /// requiring the authored asset to repeat them would reject every legitimate
    /// "layer one post-process on top" asset. The native merge re-validates the
    /// resulting pipeline (slots, ordering) and the rendering_path against the real
    /// baseline, so those invariants are still enforced -- on the merged whole.
    /// </remarks>
    public IReadOnlyList<AcaciaRenderPipelineDiagnostic> ValidateForAdditiveMerge()
    {
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        var loadedFeatures = LoadFeatureAssetsForValidation(diagnostics);
        ValidateRendererSettings(diagnostics);
        ValidateFeatureSettings(loadedFeatures, diagnostics);
        ValidateFeatureIds(loadedFeatures, diagnostics);
        ValidateFeatureDomain(loadedFeatures, diagnostics);
        return diagnostics;
    }

    private IReadOnlyList<AcaciaRenderFeatureDescriptor> LoadFeatureAssetDescriptors()
    {
        var featureAssetIds = feature_assets ?? Array.Empty<string>();
        var featuresByOrder = new List<(int Index, AcaciaRendererFeatureAsset Feature)>();
        for (int i = 0; i < featureAssetIds.Length; i++)
        {
            var assetId = featureAssetIds[i];
            if (string.IsNullOrWhiteSpace(assetId))
                continue;

            if (!AssetRef<AcaciaRendererFeatureAsset>.TryParse(assetId, out var featureRef))
                throw new InvalidOperationException(
                    $"Renderer feature asset '{assetId}' is not a valid asset reference."
                );

            using var handle = Assets.Load(featureRef);
            if (!handle.IsLoaded)
            {
                var error = handle.Error ?? "Unknown asset load failure.";
                throw new InvalidOperationException($"Renderer feature asset '{assetId}' failed to load: {error}");
            }

            featuresByOrder.Add((i, handle.Asset));
        }

        var result = new List<AcaciaRenderFeatureDescriptor>(featuresByOrder.Count);
        foreach (var item in featuresByOrder.OrderBy(item => item.Feature.order).ThenBy(item => item.Index))
        {
            var feature = item.Feature;
            result.Add(new AcaciaRenderFeatureDescriptor(feature.FeatureId, feature.enabled, feature.GetSettings()));
        }
        return result;
    }

    private List<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> LoadFeatureAssetsForValidation(
        List<AcaciaRenderPipelineDiagnostic> diagnostics
    )
    {
        var featureAssetIds = feature_assets ?? Array.Empty<string>();
        var loaded = new List<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)>();
        var seenAssetIds = new HashSet<string>(StringComparer.Ordinal);
        for (int i = 0; i < featureAssetIds.Length; i++)
        {
            var assetId = featureAssetIds[i];
            if (string.IsNullOrWhiteSpace(assetId))
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        RenderPipelineDiagnosticSeverity.Error,
                        "ACRP101",
                        $"Renderer feature_assets[{i}] is empty."
                    )
                );
                continue;
            }

            if (!seenAssetIds.Add(assetId))
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        RenderPipelineDiagnosticSeverity.Error,
                        "ACRP102",
                        $"Renderer feature asset '{assetId}' is listed more than once."
                    )
                );
            }

            if (!AssetRef<AcaciaRendererFeatureAsset>.TryParse(assetId, out var featureRef))
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        RenderPipelineDiagnosticSeverity.Error,
                        "ACRP103",
                        $"Renderer feature asset '{assetId}' is not a valid asset reference."
                    )
                );
                continue;
            }

            using var handle = Assets.Load(featureRef);
            if (!handle.IsLoaded)
            {
                var error = handle.Error ?? "Unknown asset load failure.";
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        RenderPipelineDiagnosticSeverity.Error,
                        "ACRP103",
                        $"Renderer feature asset '{assetId}' failed to load: {error}"
                    )
                );
                continue;
            }

            if (handle.Asset.order < 0)
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        RenderPipelineDiagnosticSeverity.Error,
                        "ACRP104",
                        $"Renderer feature asset '{assetId}' has a negative order value."
                    )
                );
            }

            loaded.Add((i, assetId, handle.Asset));
        }

        return loaded.OrderBy(item => item.Feature.order).ThenBy(item => item.Index).ToList();
    }

    protected virtual void ValidateRendererSettings(List<AcaciaRenderPipelineDiagnostic> diagnostics) { }

    private void ValidateFeatureDomain(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics
    )
    {
        var rejects3DFeatures = IsRenderer2D;
        var incompatibleDomainLabel = rejects3DFeatures ? "3D-only" : "2D-only";
        foreach (var item in features)
        {
            var hasIncompatibleDomain = rejects3DFeatures
                ? item.Feature is AcaciaRendererFeature3DAsset
                : item.Feature is AcaciaRendererFeature2DAsset;
            if (!hasIncompatibleDomain)
                continue;

            diagnostics.Add(
                new AcaciaRenderPipelineDiagnostic(
                    RenderPipelineDiagnosticSeverity.Error,
                    "ACRP113",
                    $"Renderer feature asset '{item.AssetId}' is {incompatibleDomainLabel} and cannot be used by "
                        + $"{RendererAssetTypeName}."
                )
            );
        }
    }

    private static void ValidateFeatureSettings(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics
    )
    {
        foreach (var item in features)
            item.Feature.ValidateSettings(item.AssetId, diagnostics);
    }

    private static void ValidateFeatureIds(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics
    )
    {
        var seenFeatureIds = new HashSet<AcaciaRenderFeatureId>();
        foreach (var item in features)
        {
            var featureId = item.Feature.FeatureId;
            if (featureId.IsEmpty)
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        RenderPipelineDiagnosticSeverity.Error,
                        "ACRP105",
                        $"Renderer feature asset '{item.AssetId}' has an empty feature ID."
                    )
                );
                continue;
            }

            if (!IsKnownFeatureId(featureId))
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        RenderPipelineDiagnosticSeverity.Error,
                        "ACRP106",
                        $"Renderer feature asset '{item.AssetId}' uses unknown feature ID '{featureId}'."
                    )
                );
            }
            else if (item.Feature.enabled && !IsNativeBackedFeatureId(featureId))
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        RenderPipelineDiagnosticSeverity.Error,
                        "ACRP112",
                        $"Renderer feature asset '{item.AssetId}' uses unsupported feature '{featureId}'."
                    )
                );
            }

            if (!seenFeatureIds.Add(featureId))
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        RenderPipelineDiagnosticSeverity.Error,
                        "ACRP107",
                        $"Renderer feature ID '{featureId}' is listed more than once."
                    )
                );
            }
        }
    }

    private void ValidateRequiredFeatures(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics
    )
    {
        var enabledFeatureIds = new HashSet<AcaciaRenderFeatureId>(
            features.Where(item => item.Feature.enabled).Select(item => item.Feature.FeatureId)
        );

        foreach (var requiredFeatureId in RequiredFeatureIds)
        {
            if (enabledFeatureIds.Contains(requiredFeatureId))
                continue;

            diagnostics.Add(
                new AcaciaRenderPipelineDiagnostic(
                    RenderPipelineDiagnosticSeverity.Error,
                    "ACRP108",
                    $"Renderer '{RendererAssetTypeName}' requires enabled feature '{requiredFeatureId}'."
                )
            );
        }
    }

    private void ValidatePathFeatureOrder(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics
    )
    {
        var enabled = features.Where(item => item.Feature.enabled).ToList();

        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.ShadowCsm,
            AcaciaRenderFeatureIds.OpaqueUnlit,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.LightClusters,
            AcaciaRenderFeatureIds.OpaqueUnlit,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.LightClusters,
            AcaciaRenderFeatureIds.DeferredLighting,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.ShadowCsm, AcaciaRenderFeatureIds.GBuffer, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.GBuffer, AcaciaRenderFeatureIds.DepthCopy, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.DepthCopy, AcaciaRenderFeatureIds.Decals, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.DepthCopy, AcaciaRenderFeatureIds.Ssao, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.DepthCopy,
            AcaciaRenderFeatureIds.ContactShadows,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.ContactShadows,
            AcaciaRenderFeatureIds.DeferredLighting,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.ContactShadows,
            AcaciaRenderFeatureIds.OpaqueUnlit,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Decals, AcaciaRenderFeatureIds.Ssao, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.Decals,
            AcaciaRenderFeatureIds.DeferredLighting,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.Ssao,
            AcaciaRenderFeatureIds.DeferredLighting,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.GBuffer,
            AcaciaRenderFeatureIds.DeferredLighting,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.DeferredLighting, AcaciaRenderFeatureIds.Ssr, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.DeferredLighting,
            AcaciaRenderFeatureIds.Subsurface,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.Subsurface,
            AcaciaRenderFeatureIds.OpaqueUnlit,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.Subsurface,
            AcaciaRenderFeatureIds.Volumetric,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Subsurface, AcaciaRenderFeatureIds.Sky, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.Subsurface,
            AcaciaRenderFeatureIds.Transparent,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Ssr, AcaciaRenderFeatureIds.Tonemap, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.Transparent,
            AcaciaRenderFeatureIds.DepthOfField,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Ssr, AcaciaRenderFeatureIds.DepthOfField, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.DepthOfField, AcaciaRenderFeatureIds.Bloom, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.DepthOfField, AcaciaRenderFeatureIds.Tonemap, diagnostics);
        // The temporal resolve takes the scene colour every scene pass drew,
        // and hands the post effects its resolved colour.
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.Transparent,
            AcaciaRenderFeatureIds.TemporalAntiAliasing,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.Ssr,
            AcaciaRenderFeatureIds.TemporalAntiAliasing,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.DepthOfField,
            AcaciaRenderFeatureIds.TemporalAntiAliasing,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.TemporalAntiAliasing,
            AcaciaRenderFeatureIds.MotionBlur,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.Transparent,
            AcaciaRenderFeatureIds.MotionBlur,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.DepthOfField,
            AcaciaRenderFeatureIds.MotionBlur,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.MotionBlur, AcaciaRenderFeatureIds.Bloom, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.MotionBlur, AcaciaRenderFeatureIds.Tonemap, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.TemporalAntiAliasing,
            AcaciaRenderFeatureIds.Bloom,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.TemporalAntiAliasing,
            AcaciaRenderFeatureIds.Tonemap,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.DeferredLighting, AcaciaRenderFeatureIds.Sky, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.DeferredLighting,
            AcaciaRenderFeatureIds.Tonemap,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.OpaqueUnlit, AcaciaRenderFeatureIds.Sky, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.DeferredLighting,
            AcaciaRenderFeatureIds.Volumetric,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.OpaqueUnlit,
            AcaciaRenderFeatureIds.Volumetric,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Volumetric, AcaciaRenderFeatureIds.Sky, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.Volumetric,
            AcaciaRenderFeatureIds.Transparent,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Volumetric, AcaciaRenderFeatureIds.Tonemap, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.OpaqueUnlit, AcaciaRenderFeatureIds.Tonemap, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.OpaqueUnlit,
            AcaciaRenderFeatureIds.WorldSprites,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.WorldSprites, AcaciaRenderFeatureIds.Tonemap, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Sky, AcaciaRenderFeatureIds.Tonemap, diagnostics);
        if (!IsRenderer2D)
            RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Tonemap, AcaciaRenderFeatureIds.Sprites, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Sprites, AcaciaRenderFeatureIds.UIWorldSpace, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.Sprites,
            AcaciaRenderFeatureIds.UIScreenCamera,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Sprites, AcaciaRenderFeatureIds.UIOverlay, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Sprites, AcaciaRenderFeatureIds.Composite, diagnostics);
        if (!IsRenderer2D)
        {
            RequireFeatureBefore(
                enabled,
                AcaciaRenderFeatureIds.Tonemap,
                AcaciaRenderFeatureIds.UIWorldSpace,
                diagnostics
            );
            RequireFeatureBefore(
                enabled,
                AcaciaRenderFeatureIds.Tonemap,
                AcaciaRenderFeatureIds.UIScreenCamera,
                diagnostics
            );
            RequireFeatureBefore(
                enabled,
                AcaciaRenderFeatureIds.Tonemap,
                AcaciaRenderFeatureIds.UIOverlay,
                diagnostics
            );
        }
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.UIWorldSpace,
            AcaciaRenderFeatureIds.Composite,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.UIScreenCamera,
            AcaciaRenderFeatureIds.Composite,
            diagnostics
        );
        if (IsRenderer2D)
            RequireFeatureBefore(
                enabled,
                AcaciaRenderFeatureIds.Composite,
                AcaciaRenderFeatureIds.UIOverlay,
                diagnostics
            );
        else
            RequireFeatureBefore(
                enabled,
                AcaciaRenderFeatureIds.UIOverlay,
                AcaciaRenderFeatureIds.Composite,
                diagnostics
            );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Tonemap, AcaciaRenderFeatureIds.Composite, diagnostics);
    }

    private static void RequireFeatureBefore(
        IReadOnlyList<(int Index, string AssetId, AcaciaRendererFeatureAsset Feature)> enabled,
        AcaciaRenderFeatureId before,
        AcaciaRenderFeatureId after,
        List<AcaciaRenderPipelineDiagnostic> diagnostics
    )
    {
        var beforeIndex = FindFeatureIndex(enabled, before);
        var afterIndex = FindFeatureIndex(enabled, after);
        if (beforeIndex < 0 || afterIndex < 0 || beforeIndex < afterIndex)
            return;

        diagnostics.Add(
            new AcaciaRenderPipelineDiagnostic(
                RenderPipelineDiagnosticSeverity.Error,
                "ACRP109",
                $"Feature '{before}' must be ordered before '{after}' in the Acacia render pipeline."
            )
        );
    }
}

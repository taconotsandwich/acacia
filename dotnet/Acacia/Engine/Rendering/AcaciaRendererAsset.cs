#nullable enable

using Acacia.Engine.Input;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

/// <summary>Renderer asset containing the ordered render-feature list.</summary>
[IgnoreUnknownKeys]
[NoRustTwin("Authoring and runtime renderer asset; Rust AcaciaRenderer stays engine-only outside script.")]
public abstract partial class AcaciaRendererAsset : AcaciaDataAsset
{
    private enum PipelineSlotKind
    {
        Color,
        Depth,
        Buffer,
    }

    private readonly record struct PipelineSlot(PipelineSlotKind Kind, string Name);

    /// <summary>Ordered asset ID list of <see cref="AcaciaRenderFeatureAsset"/> entries.</summary>
    [SerializeField]
    [Group("Features")]
    [InspectorName("Feature Assets")]
    [InspectorOrder(20)]
    private string[] _featureAssets = Array.Empty<string>();

    /// <summary>Custom <see cref="MaterialPassTag"/> names this renderer draws in addition to built-in tags.</summary>
    [SerializeField]
    [InspectorName("Drawn Pass Tags")]
    [InspectorOrder(25)]
    [EndGroup]
    private string[] _drawnPassTags = Array.Empty<string>();

    protected abstract string RendererAssetTypeName { get; }
    internal abstract IReadOnlyList<AcaciaRenderFeatureId> RequiredFeatureIds { get; }
    protected virtual bool IsRenderer2D => false;

    public IReadOnlyList<AssetRef<AcaciaRenderFeatureAsset>> FeatureAssets
    {
        get
        {
            var featureAssetIds = _featureAssets ?? Array.Empty<string>();
            var result = new List<AssetRef<AcaciaRenderFeatureAsset>>(featureAssetIds.Length);
            foreach (var assetId in featureAssetIds)
            {
                if (AssetRef<AcaciaRenderFeatureAsset>.TryParse(assetId, out var asset))
                    result.Add(asset);
                else
                    result.Add(AssetRef<AcaciaRenderFeatureAsset>.Empty);
            }
            return result;
        }
    }

    public void SetFeatureAssets(params AssetRef<AcaciaRenderFeatureAsset>[] features)
    {
        ArgumentNullException.ThrowIfNull(features);
        _featureAssets = features.Select(feature => feature.IsEmpty ? "" : feature.Id.ToString()).ToArray();
    }

    public void ClearFeatureAssets() => _featureAssets = Array.Empty<string>();

    /// <summary>Custom material pass tags this renderer declares it draws.</summary>
    public IReadOnlyList<MaterialPassTag> DrawnPassTags
    {
        get
        {
            var raw = _drawnPassTags ?? Array.Empty<string>();
            var result = new List<MaterialPassTag>(raw.Length);
            foreach (var tag in raw)
            {
                if (!string.IsNullOrWhiteSpace(tag))
                    result.Add(new MaterialPassTag(tag));
            }
            return result;
        }
    }

    public void SetDrawnPassTags(params MaterialPassTag[] tags)
    {
        ArgumentNullException.ThrowIfNull(tags);
        var unique = new List<string>(tags.Length);
        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (var tag in tags)
        {
            if (string.IsNullOrWhiteSpace(tag.Name))
                throw new ArgumentException("MaterialPassTag name must not be empty or whitespace.", nameof(tags));
            if (seen.Add(tag.Name))
                unique.Add(tag.Name);
        }
        _drawnPassTags = unique.ToArray();
    }

    public void ClearDrawnPassTags() => _drawnPassTags = Array.Empty<string>();

    internal IReadOnlyList<AcaciaRenderFeatureDescriptor> GetFeatureDescriptors() => LoadFeatureAssetDescriptors();

    internal IReadOnlyList<AcaciaRenderPipelineDiagnostic> Validate()
    {
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        var loadedFeatures = LoadFeatureAssetsForValidation(diagnostics);
        ValidateRendererSettings(diagnostics);
        ValidateDrawnPassTags(diagnostics);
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
    internal IReadOnlyList<AcaciaRenderPipelineDiagnostic> ValidateForAdditiveMerge()
    {
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        var loadedFeatures = LoadFeatureAssetsForValidation(diagnostics);
        ValidateRendererSettings(diagnostics);
        ValidateDrawnPassTags(diagnostics);
        ValidateFeatureSettings(loadedFeatures, diagnostics);
        ValidateFeatureIds(loadedFeatures, diagnostics);
        ValidateFeatureDomain(loadedFeatures, diagnostics);
        return diagnostics;
    }

    private void ValidateDrawnPassTags(List<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
        var tags = _drawnPassTags ?? Array.Empty<string>();
        for (int i = 0; i < tags.Length; i++)
        {
            if (string.IsNullOrWhiteSpace(tags[i]))
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        AcaciaRenderPipelineDiagnosticSeverity.Error,
                        "ACRP115",
                        $"Renderer drawn_pass_tags[{i}] is empty."
                    )
                );
            }
        }
    }

    private IReadOnlyList<AcaciaRenderFeatureDescriptor> LoadFeatureAssetDescriptors()
    {
        var featureAssetIds = _featureAssets ?? Array.Empty<string>();
        var result = new List<AcaciaRenderFeatureDescriptor>(featureAssetIds.Length);
        for (int i = 0; i < featureAssetIds.Length; i++)
        {
            var assetId = featureAssetIds[i];
            if (string.IsNullOrWhiteSpace(assetId))
                continue;

            if (!AssetRef<AcaciaRenderFeatureAsset>.TryParse(assetId, out var featureRef))
                throw new InvalidOperationException(
                    $"Renderer feature asset '{assetId}' is not a valid asset reference."
                );

            using var handle = Assets.Load(featureRef);
            if (!handle.IsLoaded)
            {
                var error = handle.Error ?? "Unknown asset load failure.";
                throw new InvalidOperationException($"Renderer feature asset '{assetId}' failed to load: {error}");
            }

            var feature = handle.Asset;
            result.Add(
                new AcaciaRenderFeatureDescriptor(
                    feature.FeatureId,
                    feature.Enabled,
                    feature.GetSettings(),
                    feature.Event,
                    feature.Order,
                    feature.IsScriptFeature
                )
            );
        }

        return result;
    }

    private List<(int Index, string AssetId, AcaciaRenderFeatureAsset Feature)> LoadFeatureAssetsForValidation(
        List<AcaciaRenderPipelineDiagnostic> diagnostics
    )
    {
        var featureAssetIds = _featureAssets ?? Array.Empty<string>();
        var loaded = new List<(int Index, string AssetId, AcaciaRenderFeatureAsset Feature)>();
        var seenAssetIds = new HashSet<string>(StringComparer.Ordinal);
        for (int i = 0; i < featureAssetIds.Length; i++)
        {
            var assetId = featureAssetIds[i];
            if (string.IsNullOrWhiteSpace(assetId))
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        AcaciaRenderPipelineDiagnosticSeverity.Error,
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
                        AcaciaRenderPipelineDiagnosticSeverity.Error,
                        "ACRP102",
                        $"Renderer feature asset '{assetId}' is listed more than once."
                    )
                );
            }

            if (!AssetRef<AcaciaRenderFeatureAsset>.TryParse(assetId, out var featureRef))
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        AcaciaRenderPipelineDiagnosticSeverity.Error,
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
                        AcaciaRenderPipelineDiagnosticSeverity.Error,
                        "ACRP103",
                        $"Renderer feature asset '{assetId}' failed to load: {error}"
                    )
                );
                continue;
            }

            loaded.Add((i, assetId, handle.Asset));
        }

        return loaded;
    }

    internal virtual void ValidateRendererSettings(List<AcaciaRenderPipelineDiagnostic> diagnostics) { }

    private void ValidateFeatureDomain(
        IReadOnlyList<(int Index, string AssetId, AcaciaRenderFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics
    )
    {
        var rejects3DFeatures = IsRenderer2D;
        var incompatibleDomainLabel = rejects3DFeatures ? "3D-only" : "2D-only";
        foreach (var item in features)
        {
            var hasIncompatibleDomain = rejects3DFeatures
                ? item.Feature is AcaciaRenderFeature3DAsset
                : item.Feature is AcaciaRenderFeature2DAsset;
            if (!hasIncompatibleDomain)
                continue;

            diagnostics.Add(
                new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP113",
                    $"Renderer feature asset '{item.AssetId}' is {incompatibleDomainLabel} and cannot be used by "
                        + $"{RendererAssetTypeName}."
                )
            );
        }
    }

    private static void ValidateFeatureSettings(
        IReadOnlyList<(int Index, string AssetId, AcaciaRenderFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics
    )
    {
        foreach (var item in features)
            item.Feature.ValidateSettings(item.AssetId, diagnostics);
    }

    private static void ValidateFeatureIds(
        IReadOnlyList<(int Index, string AssetId, AcaciaRenderFeatureAsset Feature)> features,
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
                        AcaciaRenderPipelineDiagnosticSeverity.Error,
                        "ACRP105",
                        $"Renderer feature asset '{item.AssetId}' has an empty feature ID."
                    )
                );
                continue;
            }

            if (item.Feature.IsScriptFeature)
            {
                if (item.Feature.Enabled && !item.Feature.Event.HasValue)
                {
                    diagnostics.Add(
                        new AcaciaRenderPipelineDiagnostic(
                            AcaciaRenderPipelineDiagnosticSeverity.Error,
                            "ACRP114",
                            $"Script render feature asset '{item.AssetId}' must specify an Event."
                        )
                    );
                }
            }
            else if (!IsKnownFeatureId(featureId))
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        AcaciaRenderPipelineDiagnosticSeverity.Error,
                        "ACRP106",
                        $"Renderer feature asset '{item.AssetId}' uses unknown feature ID '{featureId}'."
                    )
                );
            }
            else if (item.Feature.Enabled && !IsNativeBackedFeatureId(featureId))
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        AcaciaRenderPipelineDiagnosticSeverity.Error,
                        "ACRP112",
                        $"Renderer feature asset '{item.AssetId}' uses unsupported feature '{featureId}'."
                    )
                );
            }

            if (!seenFeatureIds.Add(featureId))
            {
                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        AcaciaRenderPipelineDiagnosticSeverity.Error,
                        "ACRP107",
                        $"Renderer feature ID '{featureId}' is listed more than once."
                    )
                );
            }
        }
    }

    private void ValidateRequiredFeatures(
        IReadOnlyList<(int Index, string AssetId, AcaciaRenderFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics
    )
    {
        var enabledFeatureIds = new HashSet<AcaciaRenderFeatureId>(
            features.Where(item => item.Feature.Enabled).Select(item => item.Feature.FeatureId)
        );

        foreach (var requiredFeatureId in RequiredFeatureIds)
        {
            if (enabledFeatureIds.Contains(requiredFeatureId))
                continue;

            diagnostics.Add(
                new AcaciaRenderPipelineDiagnostic(
                    AcaciaRenderPipelineDiagnosticSeverity.Error,
                    "ACRP108",
                    $"Renderer '{RendererAssetTypeName}' requires enabled feature '{requiredFeatureId}'."
                )
            );
        }
    }

    private void ValidatePathFeatureOrder(
        IReadOnlyList<(int Index, string AssetId, AcaciaRenderFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics
    )
    {
        var enabled = features.Where(item => item.Feature.Enabled).ToList();

        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Shadow, AcaciaRenderFeatureIds.Opaque, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.LightClusters, AcaciaRenderFeatureIds.Opaque, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.LightClusters,
            AcaciaRenderFeatureIds.DeferredLighting,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Shadow, AcaciaRenderFeatureIds.GBuffer, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.GBuffer, AcaciaRenderFeatureIds.DepthCopy, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.DepthCopy, AcaciaRenderFeatureIds.Decal, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.DepthCopy, AcaciaRenderFeatureIds.Ssao, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.DepthCopy,
            AcaciaRenderFeatureIds.ContactShadow,
            diagnostics
        );
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.ContactShadow,
            AcaciaRenderFeatureIds.DeferredLighting,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.ContactShadow, AcaciaRenderFeatureIds.Opaque, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Decal, AcaciaRenderFeatureIds.Ssao, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.Decal,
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
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Subsurface, AcaciaRenderFeatureIds.Opaque, diagnostics);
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
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Opaque, AcaciaRenderFeatureIds.Sky, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.DeferredLighting,
            AcaciaRenderFeatureIds.Volumetric,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Opaque, AcaciaRenderFeatureIds.Volumetric, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Volumetric, AcaciaRenderFeatureIds.Sky, diagnostics);
        RequireFeatureBefore(
            enabled,
            AcaciaRenderFeatureIds.Volumetric,
            AcaciaRenderFeatureIds.Transparent,
            diagnostics
        );
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Volumetric, AcaciaRenderFeatureIds.Tonemap, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Opaque, AcaciaRenderFeatureIds.Tonemap, diagnostics);
        RequireFeatureBefore(enabled, AcaciaRenderFeatureIds.Opaque, AcaciaRenderFeatureIds.WorldSprites, diagnostics);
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
        IReadOnlyList<(int Index, string AssetId, AcaciaRenderFeatureAsset Feature)> enabled,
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
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP109",
                $"Feature '{before}' must be ordered before '{after}' in the Acacia render pipeline."
            )
        );
    }

    private static int FindFeatureIndex(
        IReadOnlyList<(int Index, string AssetId, AcaciaRenderFeatureAsset Feature)> features,
        AcaciaRenderFeatureId featureId
    )
    {
        for (int i = 0; i < features.Count; i++)
        {
            if (features[i].Feature.FeatureId == featureId)
                return i;
        }
        return -1;
    }

    private void ValidateFeatureDependencies(
        IReadOnlyList<(int Index, string AssetId, AcaciaRenderFeatureAsset Feature)> features,
        List<AcaciaRenderPipelineDiagnostic> diagnostics
    )
    {
        var availableSlots = new HashSet<PipelineSlot> { new(PipelineSlotKind.Buffer, "light_buffer") };

        foreach (var item in features)
        {
            var feature = item.Feature;
            if (!feature.Enabled)
                continue;

            foreach (var requiredSlot in GetRequiredSlots(feature.FeatureId))
            {
                if (availableSlots.Contains(requiredSlot))
                    continue;

                diagnostics.Add(
                    new AcaciaRenderPipelineDiagnostic(
                        AcaciaRenderPipelineDiagnosticSeverity.Error,
                        "ACRP109",
                        $"Feature '{feature.FeatureId}' requires missing slot '{FormatSlot(requiredSlot)}'."
                    )
                );
            }

            foreach (var producedSlot in GetProducedSlots(feature.FeatureId))
                availableSlots.Add(producedSlot);
        }
    }

    internal static bool IsKnownFeatureId(AcaciaRenderFeatureId featureId) =>
        featureId.Value switch
        {
            AcaciaRenderFeatureIdValues.Shadow => true,
            AcaciaRenderFeatureIdValues.LightClusters => true,
            AcaciaRenderFeatureIdValues.Opaque => true,
            AcaciaRenderFeatureIdValues.Transparent => true,
            AcaciaRenderFeatureIdValues.GBuffer => true,
            AcaciaRenderFeatureIdValues.DepthCopy => true,
            AcaciaRenderFeatureIdValues.Decal => true,
            AcaciaRenderFeatureIdValues.Ssao => true,
            AcaciaRenderFeatureIdValues.Volumetric => true,
            AcaciaRenderFeatureIdValues.ContactShadow => true,
            AcaciaRenderFeatureIdValues.DeferredLighting => true,
            AcaciaRenderFeatureIdValues.Subsurface => true,
            AcaciaRenderFeatureIdValues.Sky => true,
            AcaciaRenderFeatureIdValues.HiZBuild => true,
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
            AcaciaRenderFeatureIdValues.UIOverlay => true,
            AcaciaRenderFeatureIdValues.UIScreenCamera => true,
            AcaciaRenderFeatureIdValues.UIWorldSpace => true,
            AcaciaRenderFeatureIdValues.Composite => true,
            AcaciaRenderFeatureIdValues.GpuCull => true,
            AcaciaRenderFeatureIdValues.IndirectDraw => true,
            AcaciaRenderFeatureIdValues.SkinnedMeshDeform => true,
            _ => false,
        };

    internal static bool IsNativeBackedFeatureId(AcaciaRenderFeatureId featureId) =>
        featureId.Value switch
        {
            AcaciaRenderFeatureIdValues.Shadow => true,
            AcaciaRenderFeatureIdValues.LightClusters => true,
            AcaciaRenderFeatureIdValues.Opaque => true,
            AcaciaRenderFeatureIdValues.Transparent => true,
            AcaciaRenderFeatureIdValues.GBuffer => true,
            AcaciaRenderFeatureIdValues.DepthCopy => true,
            AcaciaRenderFeatureIdValues.Decal => true,
            AcaciaRenderFeatureIdValues.Ssao => true,
            AcaciaRenderFeatureIdValues.Volumetric => true,
            AcaciaRenderFeatureIdValues.ContactShadow => true,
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
            AcaciaRenderFeatureIdValues.UIOverlay => true,
            AcaciaRenderFeatureIdValues.UIScreenCamera => true,
            AcaciaRenderFeatureIdValues.UIWorldSpace => true,
            AcaciaRenderFeatureIdValues.Composite => true,
            AcaciaRenderFeatureIdValues.IndirectDraw => true,
            _ => false,
        };

    private IReadOnlyList<PipelineSlot> GetRequiredSlots(AcaciaRenderFeatureId featureId)
    {
        if (IsRenderer2D && featureId.Value == AcaciaRenderFeatureIdValues.UIWorldSpace)
            return new[] { new PipelineSlot(PipelineSlotKind.Color, "ldr") };
        if (IsRenderer2D && featureId.Value == AcaciaRenderFeatureIdValues.UIOverlay)
        {
            return new[] { new PipelineSlot(PipelineSlotKind.Color, "swapchain") };
        }

        return featureId.Value switch
        {
            AcaciaRenderFeatureIdValues.DepthCopy => new[] { new PipelineSlot(PipelineSlotKind.Color, "emissive") },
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
            AcaciaRenderFeatureIdValues.Decal => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "depth_linear"),
                new PipelineSlot(PipelineSlotKind.Color, "albedo"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
            },
            AcaciaRenderFeatureIdValues.Ssao or AcaciaRenderFeatureIdValues.ContactShadow => new[]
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
            AcaciaRenderFeatureIdValues.HiZBuild => new[] { new PipelineSlot(PipelineSlotKind.Color, "depth_linear") },
            AcaciaRenderFeatureIdValues.Ssr => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
                new PipelineSlot(PipelineSlotKind.Color, "depth_linear"),
                new PipelineSlot(PipelineSlotKind.Color, "metallic_roughness"),
            },
            AcaciaRenderFeatureIdValues.Subsurface
            or AcaciaRenderFeatureIdValues.DepthOfField
            or AcaciaRenderFeatureIdValues.MotionBlur => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.TemporalAntiAliasing => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.Bloom => new[] { new PipelineSlot(PipelineSlotKind.Color, "hdr") },
            AcaciaRenderFeatureIdValues.ColorGrading => new[] { new PipelineSlot(PipelineSlotKind.Color, "hdr") },
            AcaciaRenderFeatureIdValues.Tonemap => new[] { new PipelineSlot(PipelineSlotKind.Color, "hdr") },
            AcaciaRenderFeatureIdValues.AntiAliasing => new[] { new PipelineSlot(PipelineSlotKind.Color, "ldr") },
            AcaciaRenderFeatureIdValues.UIOverlay => new[] { new PipelineSlot(PipelineSlotKind.Color, "ldr") },
            AcaciaRenderFeatureIdValues.UIScreenCamera => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.UIWorldSpace => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.Composite => new[] { new PipelineSlot(PipelineSlotKind.Color, "ldr") },
            _ => Array.Empty<PipelineSlot>(),
        };
    }

    private IReadOnlyList<PipelineSlot> GetProducedSlots(AcaciaRenderFeatureId featureId)
    {
        if (IsRenderer2D && featureId.Value == AcaciaRenderFeatureIdValues.UIOverlay)
        {
            return new[] { new PipelineSlot(PipelineSlotKind.Color, "swapchain") };
        }

        return featureId.Value switch
        {
            AcaciaRenderFeatureIdValues.Shadow => new[] { new PipelineSlot(PipelineSlotKind.Depth, "shadow_atlas") },
            AcaciaRenderFeatureIdValues.Opaque => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "hdr"),
                new PipelineSlot(PipelineSlotKind.Depth, "depth"),
            },
            AcaciaRenderFeatureIdValues.Transparent => new[] { new PipelineSlot(PipelineSlotKind.Color, "hdr") },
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
            AcaciaRenderFeatureIdValues.DepthCopy => new[] { new PipelineSlot(PipelineSlotKind.Color, "depth_linear") },
            AcaciaRenderFeatureIdValues.Decal => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "albedo"),
                new PipelineSlot(PipelineSlotKind.Color, "normal"),
                new PipelineSlot(PipelineSlotKind.Color, "metallic_roughness"),
            },
            AcaciaRenderFeatureIdValues.Ssao => new[] { new PipelineSlot(PipelineSlotKind.Color, "ao_blurred") },
            AcaciaRenderFeatureIdValues.ContactShadow => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "contact_shadow_mask"),
            },
            AcaciaRenderFeatureIdValues.DeferredLighting => new[] { new PipelineSlot(PipelineSlotKind.Color, "hdr") },
            AcaciaRenderFeatureIdValues.Volumetric => new[] { new PipelineSlot(PipelineSlotKind.Color, "hdr") },
            AcaciaRenderFeatureIdValues.Sky => new[] { new PipelineSlot(PipelineSlotKind.Color, "hdr") },
            AcaciaRenderFeatureIdValues.HiZBuild => new[] { new PipelineSlot(PipelineSlotKind.Buffer, "hiz_pyramid") },
            AcaciaRenderFeatureIdValues.Ssr => new[] { new PipelineSlot(PipelineSlotKind.Color, "ssr_result") },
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
            AcaciaRenderFeatureIdValues.Tonemap => new[] { new PipelineSlot(PipelineSlotKind.Color, "ldr") },
            AcaciaRenderFeatureIdValues.WorldSprites => new[] { new PipelineSlot(PipelineSlotKind.Color, "hdr") },
            AcaciaRenderFeatureIdValues.Sprites => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "ldr"),
                new PipelineSlot(PipelineSlotKind.Color, "sprite_normal"),
            },
            AcaciaRenderFeatureIdValues.AntiAliasing => new[]
            {
                new PipelineSlot(PipelineSlotKind.Color, "anti_aliased_ldr"),
            },
            AcaciaRenderFeatureIdValues.UIOverlay => new[] { new PipelineSlot(PipelineSlotKind.Color, "ldr") },
            AcaciaRenderFeatureIdValues.UIScreenCamera => new[] { new PipelineSlot(PipelineSlotKind.Color, "ldr") },
            AcaciaRenderFeatureIdValues.UIWorldSpace => new[] { new PipelineSlot(PipelineSlotKind.Color, "ldr") },
            AcaciaRenderFeatureIdValues.Composite => new[] { new PipelineSlot(PipelineSlotKind.Color, "swapchain") },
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
        var config = new Dictionary<string, object>(StringComparer.Ordinal) { ["type"] = RendererAssetTypeName };
        AddRendererSpecificConfig(config);

        var features = new List<object>();
        foreach (var feature in GetFeatureDescriptors())
        {
            if (feature.IsScriptFeature)
                continue;

            if (!IsNativeBackedFeatureId(feature.Id))
            {
                if (feature.Enabled)
                    throw new InvalidOperationException($"Renderer feature '{feature.Id}' is unsupported.");
                continue;
            }

            var settings = new Dictionary<string, object>(StringComparer.Ordinal);
            foreach (AcaciaRenderFeatureSetting setting in feature.Settings)
                settings.Add(setting.Key, setting.Value);

            var entry = new Dictionary<string, object>(StringComparer.Ordinal)
            {
                ["id"] = feature.Id.Value,
                ["enabled"] = feature.Enabled,
                ["settings"] = settings,
            };
            if (feature.Event is { } renderPassEvent)
                entry["event"] = renderPassEvent.ToString();
            if (feature.Order is { } order)
                entry["order"] = order;
            features.Add(entry);
        }
        config["features"] = features;
        var drawnPassTags = new List<object>();
        foreach (var tag in DrawnPassTags)
            drawnPassTags.Add(tag.Name);
        if (drawnPassTags.Count > 0)
            config["drawn_pass_tags"] = drawnPassTags;
        return BinaryValueWriter.EncodeTable(config);
    }

    protected virtual void AddRendererSpecificConfig(Dictionary<string, object> config) { }

    protected static void AddDefaultFeature(
        List<object> features,
        string id,
        IReadOnlyDictionary<string, object>? settings = null
    )
    {
        features.Add(
            new Dictionary<string, object>(StringComparer.Ordinal)
            {
                ["id"] = id,
                ["enabled"] = true,
                ["settings"] = settings ?? new Dictionary<string, object>(StringComparer.Ordinal),
            }
        );
    }

    protected static IReadOnlyDictionary<string, object> FeatureSettings(params (string Key, object Value)[] entries)
    {
        var settings = new Dictionary<string, object>(StringComparer.Ordinal);
        foreach ((string key, object value) in entries)
            settings.Add(key, value);
        return settings;
    }

    public void ApplyToNative() => ApplyRenderer(this);
}

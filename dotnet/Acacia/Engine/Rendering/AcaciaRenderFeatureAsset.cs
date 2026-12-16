#nullable enable
using Acacia.Engine.Serialization;
using Acacia.Shared;

namespace Acacia.Engine.Rendering;

/// <summary>Base class for authorable renderer feature data assets.</summary>
[IgnoreUnknownKeys]
public abstract class AcaciaRenderFeatureAsset : AcaciaDataAsset
{
    [SerializeField]
    [Group("Feature")]
    [InspectorName("Enabled")]
    [InspectorOrder(0)]
    [EndGroup]
    private bool _enabled = true;

    public bool Enabled
    {
        get => _enabled;
        set => _enabled = value;
    }

    internal abstract AcaciaRenderFeatureId FeatureId { get; }
    public virtual string DisplayName => FeatureId.ToString();

    /// <summary>True when this feature can be serialized into the native render pipeline today.</summary>
    internal bool IsNativeBacked => AcaciaRendererAsset.IsNativeBackedFeatureId(FeatureId);

    internal virtual IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        Array.Empty<AcaciaRenderFeatureSetting>();

    internal virtual void ValidateSettings(string assetId, IList<AcaciaRenderPipelineDiagnostic> diagnostics) { }

    internal static AcaciaRenderFeatureSetting Setting(string field, bool value) =>
        new(AcaciaNaming.StoredKey(field), value);

    internal static AcaciaRenderFeatureSetting Setting(string field, int value) =>
        new(AcaciaNaming.StoredKey(field), value);

    internal static AcaciaRenderFeatureSetting Setting(string field, float value) =>
        new(AcaciaNaming.StoredKey(field), value);

    internal static AcaciaRenderFeatureSetting Setting(string field, string value) =>
        new(AcaciaNaming.StoredKey(field), value);

    internal static void AddInvalidSetting(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics,
        string field,
        string message
    )
    {
        string key = AcaciaNaming.StoredKey(field);
        diagnostics.Add(
            new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP120",
                $"Renderer feature asset '{assetId}' has invalid setting '{key}': {message}"
            )
        );
    }

    internal static void AddUnsupportedSetting(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics,
        string field,
        string message
    )
    {
        string key = AcaciaNaming.StoredKey(field);
        diagnostics.Add(
            new AcaciaRenderPipelineDiagnostic(
                AcaciaRenderPipelineDiagnosticSeverity.Error,
                "ACRP112",
                $"Renderer feature asset '{assetId}' uses unsupported setting '{key}': {message}"
            )
        );
    }

    protected static bool IsFinite(float value) => float.IsFinite(value);
}

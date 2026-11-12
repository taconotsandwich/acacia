#nullable enable
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

/// <summary>Base class for authorable renderer feature data assets.</summary>
[IgnoreUnknownKeys]
public abstract class AcaciaRendererFeatureAsset : AcaciaData
{
    [SerializeField]
    [Group("Feature")]
    [InspectorName("Enabled")]
    [InspectorOrder(0)]
    internal bool enabled = true;
    [SerializeField]
    [InspectorName("Order")]
    [InspectorOrder(1)]
    [EndGroup]
    internal int order = 0;

    public bool Enabled
    {
        get => enabled;
        set => enabled = value;
    }

    public int Order
    {
        get => order;
        set => order = value;
    }

    public abstract AcaciaRenderFeatureId FeatureId { get; }
    public virtual string DisplayName => FeatureId.ToString();
    /// <summary>True when this feature can be serialized into the native render pipeline today.</summary>
    public bool IsNativeBacked => AcaciaRendererAsset.IsNativeBackedFeatureId(FeatureId);

    internal virtual IReadOnlyList<AcaciaRenderFeatureSetting> GetSettings() =>
        Array.Empty<AcaciaRenderFeatureSetting>();

    public virtual void ValidateSettings(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics)
    {
    }

    internal static AcaciaRenderFeatureSetting Setting(string key, bool value) =>
        new(key, value);

    internal static AcaciaRenderFeatureSetting Setting(string key, int value) =>
        new(key, value);

    internal static AcaciaRenderFeatureSetting Setting(string key, float value) =>
        new(key, value);

    internal static AcaciaRenderFeatureSetting Setting(string key, string value) =>
        new(key, value);

    protected static void AddInvalidSetting(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics,
        string setting,
        string message)
    {
        diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
            AcaciaRenderPipelineDiagnosticSeverity.Error,
            "ACRP120",
            $"Renderer feature asset '{assetId}' has invalid setting '{setting}': {message}"));
    }

    protected static void AddUnsupportedSetting(
        string assetId,
        IList<AcaciaRenderPipelineDiagnostic> diagnostics,
        string setting,
        string message)
    {
        diagnostics.Add(new AcaciaRenderPipelineDiagnostic(
            AcaciaRenderPipelineDiagnosticSeverity.Error,
            "ACRP112",
            $"Renderer feature asset '{assetId}' uses unsupported setting '{setting}': {message}"));
    }

    protected static bool IsFinite(float value) =>
        float.IsFinite(value);
}

public abstract class AcaciaRendererFeatureAsset3D : AcaciaRendererFeatureAsset
{
}

public abstract class AcaciaRendererFeatureAsset2D : AcaciaRendererFeatureAsset
{
}

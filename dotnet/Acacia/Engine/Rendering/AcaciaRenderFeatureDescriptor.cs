#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Resolved renderer feature data ready to serialize into the native pipeline config.</summary>
internal sealed record AcaciaRenderFeatureDescriptor(
    AcaciaRenderFeatureId Id,
    bool Enabled,
    IReadOnlyList<AcaciaRenderFeatureSetting> Settings,
    RenderPassEvent? Event = null,
    int? Order = null,
    bool IsScriptFeature = false
);

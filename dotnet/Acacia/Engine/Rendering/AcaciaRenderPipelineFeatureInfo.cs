#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Read-only metadata for a feature currently registered in the native render pipeline.</summary>
internal readonly record struct AcaciaRenderPipelineFeatureInfo(
    int Index,
    AcaciaRenderFeatureId Id,
    string Name,
    bool Enabled
);

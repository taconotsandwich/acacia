#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Read-only metadata for a feature currently registered in a native renderer.</summary>
internal readonly record struct AcaciaRenderFeatureInfo(int Index, AcaciaRenderFeatureId Id, string Name, bool Enabled);

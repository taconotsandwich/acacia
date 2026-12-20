#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Read-only metadata for a feature currently registered in a native renderer.</summary>
[NoRustTwin("Rust AcaciaRenderFeatureInfo carries engine-only PipelineSlot metadata and stays out of script.")]
public readonly record struct AcaciaRenderFeatureInfo(int Index, string Id, string Name, bool Enabled);

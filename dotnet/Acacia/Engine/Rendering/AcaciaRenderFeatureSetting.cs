#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>A native renderer feature setting key/value pair.</summary>
internal readonly record struct AcaciaRenderFeatureSetting(string Key, object Value);

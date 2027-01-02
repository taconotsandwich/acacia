#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>Rendering path used by an <c>AcaciaRenderer3DAsset</c>.</summary>
public enum RenderingPath : byte
{
    Deferred = 0,
    Forward = 1,
    ForwardPlus = 2,
}

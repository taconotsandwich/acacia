#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>Rendering path used by an <see cref="AcaciaRenderer3DAsset"/>.</summary>
public enum RenderingPath : byte
{
    Deferred = 0,
    Forward = 1,
    ForwardPlus = 2,
}

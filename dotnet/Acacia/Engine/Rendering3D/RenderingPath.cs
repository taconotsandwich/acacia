#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>Rendering path used by an <see cref="acacia.render.renderer3d"/>.</summary>
public enum RenderingPath
{
    Forward = 0,
    ForwardPlus = 1,
    Deferred = 2,
}

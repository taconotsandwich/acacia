using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering3D;

namespace Acacia.Engine.Tweening;

public static partial class TweenTarget
{
    /// <summary>
    /// The float property <paramref name="key"/> of the material the renderer on <paramref name="renderer"/>
    /// draws, written as that renderer's override: the tween changes this object only.
    /// </summary>
    public static TweenTarget<float> MaterialFloat(Entity renderer, MaterialPropertyKey key) =>
        MaterialTarget<float>(renderer, key);

    /// <summary>RGB properties require alpha one; RGBA properties animate every channel.</summary>
    public static TweenTarget<Color> MaterialColor(Entity renderer, MaterialPropertyKey key) =>
        MaterialColor<Color>(renderer, key);

    /// <summary>Use Vector4 for unrestricted RGBA, including HDR material values.</summary>
    public static TweenTarget<T> MaterialColor<T>(Entity renderer, MaterialPropertyKey key)
        where T : unmanaged
    {
        RequireRgba<T>();
        return MaterialTarget<T>(renderer, key);
    }

    private static TweenTarget<T> MaterialTarget<T>(Entity renderer, MaterialPropertyKey key)
        where T : unmanaged
    {
        RequireEntityIdentity(renderer);
        return new(new(default, Adapter: new("material", Entity: renderer.Bits, Key: key.Bits)));
    }
}

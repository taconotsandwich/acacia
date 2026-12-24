using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering3D;

namespace Acacia.Engine.Tweening;

public static partial class TweenTargets
{
    /// <summary>
    /// The float property <paramref name="key"/> of the material the renderer draws, written as that
    /// renderer's override: the tween changes this object only.
    /// </summary>
    public static TweenTarget<float> MaterialFloat(MaterialOverrides overrides, MaterialPropertyKey key)
    {
        ArgumentNullException.ThrowIfNull(overrides);
        return MaterialTarget<float>(overrides, key);
    }

    /// <summary>RGB properties require alpha one; RGBA properties animate every channel.</summary>
    public static TweenTarget<Color> MaterialColor(MaterialOverrides overrides, MaterialPropertyKey key) =>
        MaterialColor<Color>(overrides, key);

    /// <summary>Use Vector4 for unrestricted RGBA, including HDR material values.</summary>
    public static TweenTarget<T> MaterialColor<T>(MaterialOverrides overrides, MaterialPropertyKey key)
        where T : unmanaged
    {
        ArgumentNullException.ThrowIfNull(overrides);
        RequireRgba<T>();
        return MaterialTarget<T>(overrides, key);
    }

    private static TweenTarget<T> MaterialTarget<T>(MaterialOverrides overrides, MaterialPropertyKey key)
        where T : unmanaged
    {
        RequireEntityIdentity(overrides.Entity);
        return new(new(default, Adapter: new("material", Entity: overrides.Entity.Bits, Key: key.Bits)));
    }
}

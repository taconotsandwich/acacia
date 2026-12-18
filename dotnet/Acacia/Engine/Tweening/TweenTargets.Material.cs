using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;

namespace Acacia.Engine.Tweening;

public static partial class TweenTargets
{
    /// <summary>Parameter names match native fields or authored shader properties.</summary>
    public static TweenTarget<float> MaterialFloat(Material material, string parameter)
    {
        ArgumentNullException.ThrowIfNull(material);
        return MaterialTarget<float>(material.IdLo, material.IdHi, parameter);
    }

    /// <summary>RGB parameters require alpha one; RGBA parameters animate every channel.</summary>
    public static TweenTarget<Color> MaterialColor(Material material, string parameter) =>
        MaterialColor<Color>(material, parameter);

    /// <summary>Use Vector4 for unrestricted RGBA, including HDR material values.</summary>
    public static TweenTarget<T> MaterialColor<T>(Material material, string parameter)
        where T : unmanaged
    {
        ArgumentNullException.ThrowIfNull(material);
        RequireRgba<T>();
        return MaterialTarget<T>(material.IdLo, material.IdHi, parameter);
    }

    public static TweenTarget<float> MaterialFloat(ProjectMaterial material, string parameter)
    {
        ArgumentNullException.ThrowIfNull(material);
        var (lo, hi) = Material.GuidToLoHi(material.Asset.Id.Value);
        return MaterialTarget<float>(lo, hi, parameter);
    }

    public static TweenTarget<Color> MaterialColor(ProjectMaterial material, string parameter) =>
        MaterialColor<Color>(material, parameter);

    public static TweenTarget<T> MaterialColor<T>(ProjectMaterial material, string parameter)
        where T : unmanaged
    {
        ArgumentNullException.ThrowIfNull(material);
        RequireRgba<T>();
        var (lo, hi) = Material.GuidToLoHi(material.Asset.Id.Value);
        return MaterialTarget<T>(lo, hi, parameter);
    }

    private static TweenTarget<T> MaterialTarget<T>(ulong lo, ulong hi, string parameter)
        where T : unmanaged
    {
        TweenErrors.RequireName(parameter);
        if ((lo | hi) == 0)
            throw TweenErrors.Create(TweenError.MissingBinding, "A material target needs an asset identity.");
        return new(new(default, Adapter: new("material", IdLo: lo, IdHi: hi, Parameter: parameter)));
    }
}

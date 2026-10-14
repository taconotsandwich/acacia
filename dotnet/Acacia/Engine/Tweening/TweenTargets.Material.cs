using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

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
    public static TweenTarget<Color> MaterialColor(Material material, string parameter)
    {
        ArgumentNullException.ThrowIfNull(material);
        return MaterialTarget<Color>(material.IdLo, material.IdHi, parameter);
    }

    public static TweenTarget<float> MaterialFloat(ProjectMaterial material, string parameter)
    {
        ArgumentNullException.ThrowIfNull(material);
        var (lo, hi) = Material.GuidToLoHi(material.Asset.Id.Value);
        return MaterialTarget<float>(lo, hi, parameter);
    }

    public static TweenTarget<Color> MaterialColor(ProjectMaterial material, string parameter)
    {
        ArgumentNullException.ThrowIfNull(material);
        var (lo, hi) = Material.GuidToLoHi(material.Asset.Id.Value);
        return MaterialTarget<Color>(lo, hi, parameter);
    }

    private static TweenTarget<T> MaterialTarget<T>(ulong lo, ulong hi, string parameter) where T : unmanaged
    {
        TweenErrors.RequireName(parameter);
        if ((lo | hi) == 0) throw TweenErrors.Create(TweenError.MissingBinding, "A material target needs an asset identity.");
        return new(new(default, Adapter: new("material", IdLo: lo, IdHi: hi, Parameter: parameter)));
    }
}

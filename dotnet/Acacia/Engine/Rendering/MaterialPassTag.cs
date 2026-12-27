#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// Open named tag identifying the role a material pass plays. Built-in renderers
/// draw every tag in <see cref="BuiltIn"/>; an untagged pass defaults to
/// <see cref="Opaque"/>.
/// </summary>
public readonly struct MaterialPassTag : IEquatable<MaterialPassTag>
{
    private const string OpaqueName = "opaque";
    private const string TransparentName = "transparent";
    private const string ShadowName = "shadow";
    private const string DepthOnlyName = "depth_only";
    private const string UIName = "ui";
    private const string SpriteName = "sprite";

    private readonly string? _name;

    public static MaterialPassTag Opaque { get; } = new(OpaqueName);
    public static MaterialPassTag Transparent { get; } = new(TransparentName);
    public static MaterialPassTag Shadow { get; } = new(ShadowName);
    public static MaterialPassTag DepthOnly { get; } = new(DepthOnlyName);
    public static MaterialPassTag UI { get; } = new(UIName);
    public static MaterialPassTag Sprite { get; } = new(SpriteName);

    public static IReadOnlyList<MaterialPassTag> BuiltIn { get; } =
    [Opaque, Transparent, Shadow, DepthOnly, UI, Sprite];

    public MaterialPassTag(string name)
    {
        ArgumentNullException.ThrowIfNull(name);
        _name = name;
    }

    public string Name => _name ?? OpaqueName;

    public bool IsBuiltIn =>
        Name is OpaqueName or TransparentName or ShadowName or DepthOnlyName or UIName or SpriteName;

    public bool DefaultDepthWrite => this != Transparent && this != UI && this != Sprite;

    public bool Equals(MaterialPassTag other) => string.Equals(Name, other.Name, StringComparison.Ordinal);

    public override bool Equals(object? obj) => obj is MaterialPassTag other && Equals(other);

    public override int GetHashCode() => StringComparer.Ordinal.GetHashCode(Name);

    public override string ToString() => Name;

    public static bool operator ==(MaterialPassTag left, MaterialPassTag right) => left.Equals(right);

    public static bool operator !=(MaterialPassTag left, MaterialPassTag right) => !left.Equals(right);
}

using Acacia.Shared;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Names one property of a material: the xxHash64 (seed 0) of the property's UTF-8 name, the key the
/// engine's material layouts use. Built-in material kinds publish theirs in <see cref="PbrMaterialKeys"/>
/// and its siblings; a project shader's property is named by its shader property name.
/// </summary>
public readonly struct MaterialPropertyKey : IEquatable<MaterialPropertyKey>
{
    /// <summary>The key of the material property named <paramref name="name"/>.</summary>
    public MaterialPropertyKey(string name)
    {
        ArgumentNullException.ThrowIfNull(name);
        Bits = XxHash64.HashUtf8(name);
    }

    /// <summary>The hash the engine's C ABI and the tween wire carry.</summary>
    internal ulong Bits { get; }

    public bool Equals(MaterialPropertyKey other) => Bits == other.Bits;

    public override bool Equals(object? obj) => obj is MaterialPropertyKey other && Equals(other);

    public override int GetHashCode() => Bits.GetHashCode();

    public static bool operator ==(MaterialPropertyKey left, MaterialPropertyKey right) => left.Equals(right);

    public static bool operator !=(MaterialPropertyKey left, MaterialPropertyKey right) => !left.Equals(right);

    public override string ToString() => $"MaterialPropertyKey(0x{Bits:x16})";
}

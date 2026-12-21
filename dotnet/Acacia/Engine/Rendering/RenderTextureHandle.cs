#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// Typed handle to a texture declared or imported in a <see cref="RenderGraph"/>.
/// Handles are scoped to the graph instance that produced them.
/// </summary>
public readonly struct RenderTextureHandle : IEquatable<RenderTextureHandle>
{
    internal readonly ulong Raw;

    internal RenderTextureHandle(ulong raw)
    {
        Raw = raw;
    }

    /// <summary>Sentinel invalid texture handle.</summary>
    public static RenderTextureHandle Invalid => default;

    /// <summary>Whether this handle references a non-null graph resource slot.</summary>
    public bool IsValid => (uint)(Raw >> 32) != 0;

    public bool Equals(RenderTextureHandle other) => Raw == other.Raw;

    public override bool Equals(object? obj) => obj is RenderTextureHandle other && Equals(other);

    public override int GetHashCode() => Raw.GetHashCode();

    public override string ToString() => IsValid ? $"RenderTextureHandle(0x{Raw:X16})" : "RenderTextureHandle.Invalid";

    public static bool operator ==(RenderTextureHandle left, RenderTextureHandle right) => left.Equals(right);

    public static bool operator !=(RenderTextureHandle left, RenderTextureHandle right) => !left.Equals(right);
}

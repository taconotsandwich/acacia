#nullable enable

namespace Acacia.Engine.UI;

/// <summary>
/// Typed reference to a 2D or 3D node used to place a world-space UI canvas.
/// </summary>
public readonly struct UiWorldPlacement : IEquatable<UiWorldPlacement>
{
    internal readonly EntityRef Inner;

    private UiWorldPlacement(EntityRef entity)
    {
        EntityGuards.EnsureAlive(entity.Inner);
        Inner = entity;
    }

    public EntityRef Entity => Inner;

    public static UiWorldPlacement From(Node2D node)
    {
        ArgumentNullException.ThrowIfNull(node);
        return new UiWorldPlacement(node.Entity);
    }

    public static UiWorldPlacement From(Node3D node)
    {
        ArgumentNullException.ThrowIfNull(node);
        return new UiWorldPlacement(node.Entity);
    }

    internal static UiWorldPlacement FromEntityUnchecked(EntityRef entity) => new(entity);

    public bool Equals(UiWorldPlacement other) => Inner == other.Inner;
    public override bool Equals(object? obj) => obj is UiWorldPlacement other && Equals(other);
    public override int GetHashCode() => Inner.GetHashCode();
    public static bool operator ==(UiWorldPlacement left, UiWorldPlacement right) => left.Equals(right);
    public static bool operator !=(UiWorldPlacement left, UiWorldPlacement right) => !left.Equals(right);
    public override string ToString() => Inner.ToString();
}

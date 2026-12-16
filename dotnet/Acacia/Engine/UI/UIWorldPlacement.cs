#nullable enable

namespace Acacia.Engine.UI;

/// <summary>
/// Typed reference to a 2D or 3D node used to place a world-space UI canvas.
/// </summary>
public readonly struct UIWorldPlacement : IEquatable<UIWorldPlacement>
{
    internal readonly EntityRef Inner;

    private UIWorldPlacement(EntityRef entity)
    {
        EntityGuards.EnsureAlive(entity.Inner);
        Inner = entity;
    }

    public EntityRef Entity => Inner;

    public static UIWorldPlacement From(Node2D node)
    {
        ArgumentNullException.ThrowIfNull(node);
        return new UIWorldPlacement(node.Entity);
    }

    public static UIWorldPlacement From(Node3D node)
    {
        ArgumentNullException.ThrowIfNull(node);
        return new UIWorldPlacement(node.Entity);
    }

    internal static UIWorldPlacement FromEntityUnchecked(EntityRef entity) => new(entity);

    public bool Equals(UIWorldPlacement other) => Inner == other.Inner;

    public override bool Equals(object? obj) => obj is UIWorldPlacement other && Equals(other);

    public override int GetHashCode() => Inner.GetHashCode();

    public static bool operator ==(UIWorldPlacement left, UIWorldPlacement right) => left.Equals(right);

    public static bool operator !=(UIWorldPlacement left, UIWorldPlacement right) => !left.Equals(right);

    public override string ToString() => Inner.ToString();
}

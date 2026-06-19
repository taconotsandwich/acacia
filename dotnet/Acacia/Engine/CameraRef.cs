#nullable enable

namespace Acacia.Engine;

/// <summary>
/// Typed reference to an entity that owns a 2D or 3D camera component.
/// </summary>
public readonly struct CameraRef : IEquatable<CameraRef>
{
    internal readonly EntityRef Inner;

    private CameraRef(EntityRef entity)
    {
        EntityGuards.EnsureAlive(entity.Inner);
        Inner = entity;
    }

    public EntityRef Entity => Inner;

    public static CameraRef From(Camera2D camera)
    {
        ArgumentNullException.ThrowIfNull(camera);
        return new CameraRef(camera.Entity);
    }

    public static CameraRef From(Camera3D camera)
    {
        ArgumentNullException.ThrowIfNull(camera);
        return new CameraRef(camera.Entity);
    }

    internal static CameraRef FromEntityUnchecked(EntityRef entity) => new(entity);

    public bool Equals(CameraRef other) => Inner == other.Inner;
    public override bool Equals(object? obj) => obj is CameraRef other && Equals(other);
    public override int GetHashCode() => Inner.GetHashCode();
    public static bool operator ==(CameraRef left, CameraRef right) => left.Equals(right);
    public static bool operator !=(CameraRef left, CameraRef right) => !left.Equals(right);
    public override string ToString() => Inner.ToString();
}

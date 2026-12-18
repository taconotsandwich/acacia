#nullable enable

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
using Camera2D = Acacia.Engine.Rendering2D.Camera2D;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
using Camera3D = Acacia.Engine.Rendering3D.Camera3D;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_CAMERAS
using Acacia.Engine.Cameras;
#endif

namespace Acacia.Engine.Rendering;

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

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
    public static CameraRef From(Camera2D camera)
    {
        ArgumentNullException.ThrowIfNull(camera);
        return new CameraRef(camera.Entity);
    }
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
    public static CameraRef From(Camera3D camera)
    {
        ArgumentNullException.ThrowIfNull(camera);
        return new CameraRef(camera.Entity);
    }
#endif

    internal static CameraRef FromEntityUnchecked(EntityRef entity) => new(entity);

    public bool Equals(CameraRef other) => Inner == other.Inner;

    public override bool Equals(object? obj) => obj is CameraRef other && Equals(other);

    public override int GetHashCode() => Inner.GetHashCode();

    public static bool operator ==(CameraRef left, CameraRef right) => left.Equals(right);

    public static bool operator !=(CameraRef left, CameraRef right) => !left.Equals(right);

    public override string ToString() => Inner.ToString();
}

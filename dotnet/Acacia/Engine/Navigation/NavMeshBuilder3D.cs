#nullable enable
using System.Numerics;
using System.Runtime.CompilerServices;
using Acacia.Engine.Navigation3D;

namespace Acacia.Engine.Navigation;

/// <summary>
/// Handle-owning wrapper over a native <c>NavMeshBuilder3D</c>. Lets C# callers
/// stage non-trivial bake input (multiple surfaces, obstacles, area
/// modifiers, off-mesh links) and then drive a tiled bake through
/// <see cref="NavMesh3D.BakeTiled(NavMeshBuilder3D, FfiNavMeshBakeSettings3D, float, uint)"/>.
///
/// Mirrors <see cref="TiledNavMesh3D"/> in shape: opaque non-zero handle held
/// for the lifetime of the instance, <see cref="IDisposable"/> releases the
/// native registry entry. Disposing twice is safe.
/// </summary>
public sealed class NavMeshBuilder3D : IDisposable
{
    private const byte AreaInheritNative = 0xFF;

    private ulong _handle;
    private bool _disposed;

    /// <summary>Native handle. Internal so the static
    /// <see cref="NavMesh3D.BakeTiled(NavMeshBuilder3D, FfiNavMeshBakeSettings3D, float, uint)"/>
    /// overload can route the bake call through this builder without exposing the
    /// pointer to user code.</summary>
    internal ulong Handle => _handle;

    /// <summary>
    /// Allocate a fresh empty builder.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// The native allocator returned a zero handle.
    /// </exception>
    public NavMeshBuilder3D()
    {
        ulong handle = NativeMethods.acacia_nav3d_builder_create();
        if (handle == 0)
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to allocate native NavMeshBuilder3D"));
        _handle = handle;
    }

    /// <summary>
    /// Append a triangle surface (vertices + indices). <paramref name="areaId"/>
    /// is the per-surface area override; pass <c>null</c> to keep the bake's
    /// default Walkable area.
    /// </summary>
    /// <exception cref="ObjectDisposedException">This instance is disposed.</exception>
    /// <exception cref="ArgumentException">
    /// <paramref name="vertices"/> or <paramref name="indices"/> is empty.
    /// </exception>
    /// <exception cref="InvalidOperationException">
    /// The native call failed.
    /// </exception>
    public void AddSurface(
        ReadOnlySpan<Vector3> vertices,
        ReadOnlySpan<uint> indices,
        byte? areaId = null)
    {
        ThrowIfDisposed();
        if (vertices.IsEmpty)
            throw new ArgumentException("vertices must not be empty.", nameof(vertices));
        if (indices.IsEmpty)
            throw new ArgumentException("indices must not be empty.", nameof(indices));
        NavigationGuards.RequireTriangleIndices(indices, vertices.Length, nameof(indices));

        // Repack into the FFI Vec3 layout (System.Numerics.Vector3 has padding
        // alignment differences on some runtimes, so we copy through Vec3 to
        // make the marshal explicit).
        var ffiVerts = new Vec3[vertices.Length];
        for (int i = 0; i < vertices.Length; i++)
        {
            NavigationGuards.RequireFinite(vertices[i], nameof(vertices));
            ffiVerts[i] = new Vec3 { X = vertices[i].X, Y = vertices[i].Y, Z = vertices[i].Z };
        }

        byte nativeAreaId = areaId ?? AreaInheritNative;

        unsafe
        {
            fixed (Vec3* vPtr = ffiVerts)
            fixed (uint* iPtr = indices)
            {
                byte ok = NativeMethods.acacia_nav3d_builder_add_surface(
                    _handle,
                    (IntPtr)vPtr,
                    (uint)ffiVerts.Length,
                    (IntPtr)iPtr,
                    (uint)indices.Length,
                    nativeAreaId);
                if (!NavigationGuards.ReadBoolByte(ok, nameof(AddSurface)))
                    throw new InvalidOperationException(
                        NativeErrors.Describe("acacia_nav3d_builder_add_surface failed"));
            }
        }
    }

    /// <summary>
    /// Append a box obstacle. <paramref name="rotationY"/> is a rotation
    /// around the world Y axis in radians.
    /// </summary>
    /// <exception cref="ObjectDisposedException">This instance is disposed.</exception>
    /// <exception cref="InvalidOperationException">The native call failed.</exception>
    public void AddObstacleBox(Vector3 center, Vector3 halfExtents, float rotationY = 0f)
    {
        ThrowIfDisposed();
        NavigationGuards.RequireFinite(center, nameof(center));
        NavigationGuards.RequireFinite(halfExtents, nameof(halfExtents));
        NavigationGuards.RequirePositive(halfExtents.X, nameof(halfExtents));
        NavigationGuards.RequirePositive(halfExtents.Y, nameof(halfExtents));
        NavigationGuards.RequirePositive(halfExtents.Z, nameof(halfExtents));
        NavigationGuards.RequireFinite(rotationY, nameof(rotationY));
        byte ok = NativeMethods.acacia_nav3d_builder_add_obstacle_box(
            _handle,
            ToVec3(center),
            ToVec3(halfExtents),
            rotationY);
        if (!NavigationGuards.ReadBoolByte(ok, nameof(AddObstacleBox)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav3d_builder_add_obstacle_box failed"));
    }

    /// <summary>
    /// Append a cylinder (capsule) obstacle.
    /// </summary>
    /// <exception cref="ObjectDisposedException">This instance is disposed.</exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="height"/> or <paramref name="radius"/> is not positive
    /// and finite.
    /// </exception>
    /// <exception cref="InvalidOperationException">The native call failed.</exception>
    public void AddObstacleCapsule(Vector3 baseCenter, float height, float radius)
    {
        ThrowIfDisposed();
        NavigationGuards.RequireFinite(baseCenter, nameof(baseCenter));
        NavigationGuards.RequirePositive(height, nameof(height));
        NavigationGuards.RequirePositive(radius, nameof(radius));
        byte ok = NativeMethods.acacia_nav3d_builder_add_obstacle_cylinder(
            _handle,
            ToVec3(baseCenter),
            height,
            radius);
        if (!NavigationGuards.ReadBoolByte(ok, nameof(AddObstacleCapsule)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav3d_builder_add_obstacle_cylinder failed"));
    }

    /// <summary>
    /// Append a box area modifier volume. Cells inside <paramref name="min"/>
    /// to <paramref name="max"/> (world-space AABB corners) are rewritten to
    /// <paramref name="areaId"/> during bake.
    /// </summary>
    /// <exception cref="ObjectDisposedException">This instance is disposed.</exception>
    /// <exception cref="InvalidOperationException">The native call failed.</exception>
    public void AddAreaModifier(Vector3 min, Vector3 max, byte areaId)
    {
        ThrowIfDisposed();
        NavigationGuards.RequireFinite(min, nameof(min));
        NavigationGuards.RequireFinite(max, nameof(max));
        if (min.X > max.X || min.Y > max.Y || min.Z > max.Z)
            throw new ArgumentException("Area modifier min must be less than or equal to max on every axis.", nameof(min));
        byte ok = NativeMethods.acacia_nav3d_builder_add_area_modifier(
            _handle,
            ToVec3(min),
            ToVec3(max),
            areaId);
        if (!NavigationGuards.ReadBoolByte(ok, nameof(AddAreaModifier)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav3d_builder_add_area_modifier failed"));
    }

    /// <summary>
    /// Append an off-mesh link. <paramref name="radius"/> is the link's
    /// traversal half-width.
    /// </summary>
    /// <exception cref="ObjectDisposedException">This instance is disposed.</exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="radius"/> is not positive and finite.
    /// </exception>
    /// <exception cref="InvalidOperationException">The native call failed.</exception>
    public void AddOffMeshLink(
        Vector3 start,
        Vector3 end,
        float radius,
        bool bidirectional,
        byte areaId)
    {
        ThrowIfDisposed();
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(end, nameof(end));
        NavigationGuards.RequirePositive(radius, nameof(radius));
        byte ok = NativeMethods.acacia_nav3d_builder_add_off_mesh_link(
            _handle,
            ToVec3(start),
            ToVec3(end),
            radius,
            bidirectional ? (byte)1 : (byte)0,
            areaId);
        if (!NavigationGuards.ReadBoolByte(ok, nameof(AddOffMeshLink)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav3d_builder_add_off_mesh_link failed"));
    }

    /// <summary>
    /// Clear the builder's staged input without destroying the handle. Useful
    /// when the same builder is reused for multiple bakes with different
    /// settings.
    /// </summary>
    /// <exception cref="ObjectDisposedException">This instance is disposed.</exception>
    public void Clear()
    {
        ThrowIfDisposed();
        byte ok = NativeMethods.acacia_nav3d_builder_clear(_handle);
        if (!NavigationGuards.ReadBoolByte(ok, nameof(Clear)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav3d_builder_clear failed"));
    }

    /// <summary>Release the native handle. Idempotent.</summary>
    public void Dispose()
    {
        if (_disposed)
            return;
        _disposed = true;
        if (_handle != 0)
        {
            NativeMethods.acacia_nav3d_builder_destroy(_handle);
            _handle = 0;
        }
        GC.SuppressFinalize(this);
    }

    /// <summary>Defensive finalizer: never leak the native handle.</summary>
    ~NavMeshBuilder3D()
    {
        if (_handle != 0)
        {
            NativeMethods.acacia_nav3d_builder_destroy(_handle);
            _handle = 0;
        }
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private void ThrowIfDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(NavMeshBuilder3D));
    }

    private static Vec3 ToVec3(Vector3 v) => new() { X = v.X, Y = v.Y, Z = v.Z };
}

#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

public sealed class NavMeshBuilder2D : IDisposable
{
    private ulong _handle;

    public NavMeshBuilder2D()
    {
        _handle = NativeMethods.acacia_nav2d_builder_create();
        if (_handle == 0)
            throw new InvalidOperationException(NativeErrors.Describe("Failed to allocate NavMeshBuilder2D"));
    }

    public void AddOutline(ReadOnlySpan<Vector2> points, byte? areaId = null)
    {
        ThrowIfDisposed();
        if (areaId.HasValue)
            NavigationGuards.RequireAreaIndex(areaId.Value, nameof(areaId));
        Vec2[] nativePoints = Points(points, 3);
        unsafe
        {
            fixed (Vec2* ptr = nativePoints)
                RequireTrue(
                    NativeMethods.acacia_nav2d_builder_add_outline(
                        _handle,
                        (IntPtr)ptr,
                        (uint)nativePoints.Length,
                        areaId ?? 255
                    ),
                    nameof(AddOutline)
                );
        }
    }

    public void AddObstacleCircle(Vector2 center, float radius)
    {
        ThrowIfDisposed();
        NavigationGuards.RequireFinite(center, nameof(center));
        NavigationGuards.RequirePositive(radius, nameof(radius));
        RequireTrue(
            NativeMethods.acacia_nav2d_builder_add_obstacle_circle(_handle, ToNative(center), radius),
            nameof(AddObstacleCircle)
        );
    }

    public void AddObstacleBox(Vector2 center, Vector2 halfExtents, float rotation = 0f)
    {
        ThrowIfDisposed();
        NavigationGuards.RequireFinite(center, nameof(center));
        NavigationGuards.RequirePositive(halfExtents.X, nameof(halfExtents));
        NavigationGuards.RequirePositive(halfExtents.Y, nameof(halfExtents));
        NavigationGuards.RequireFinite(rotation, nameof(rotation));
        RequireTrue(
            NativeMethods.acacia_nav2d_builder_add_obstacle_box(
                _handle,
                ToNative(center),
                ToNative(halfExtents),
                rotation
            ),
            nameof(AddObstacleBox)
        );
    }

    public void AddObstaclePolygon(ReadOnlySpan<Vector2> points)
    {
        ThrowIfDisposed();
        Vec2[] nativePoints = Points(points, 3);
        unsafe
        {
            fixed (Vec2* ptr = nativePoints)
                RequireTrue(
                    NativeMethods.acacia_nav2d_builder_add_obstacle_polygon(
                        _handle,
                        (IntPtr)ptr,
                        (uint)nativePoints.Length
                    ),
                    nameof(AddObstaclePolygon)
                );
        }
    }

    public void AddObstaclePolyline(ReadOnlySpan<Vector2> points)
    {
        ThrowIfDisposed();
        Vec2[] nativePoints = Points(points, 2);
        unsafe
        {
            fixed (Vec2* ptr = nativePoints)
                RequireTrue(
                    NativeMethods.acacia_nav2d_builder_add_obstacle_polyline(
                        _handle,
                        (IntPtr)ptr,
                        (uint)nativePoints.Length
                    ),
                    nameof(AddObstaclePolyline)
                );
        }
    }

    public void AddSources(EntityRef root)
    {
        ThrowIfDisposed();
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav2d_builder_add_sources(_handle, root.Inner),
            $"NavMeshBuilder2D.{nameof(AddSources)} failed"
        );
    }

    public void Bake(uint agentTypeId, NavMeshBakeSettings2D settings)
    {
        ThrowIfDisposed();
        if (settings.MaxVertsPerPoly < 3)
            throw new ArgumentOutOfRangeException(nameof(settings), "MaxVertsPerPoly must be at least 3.");
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav2d_builder_bake(_handle, settings.ToNative(), agentTypeId),
            $"NavMeshBuilder2D.{nameof(Bake)} failed"
        );
    }

    public void Clear()
    {
        ThrowIfDisposed();
        RequireTrue(NativeMethods.acacia_nav2d_builder_clear(_handle), nameof(Clear));
    }

    public void Dispose()
    {
        Release();
        GC.SuppressFinalize(this);
    }

    ~NavMeshBuilder2D() => Release();

    private void Release()
    {
        if (_handle == 0)
            return;
        NativeMethods.acacia_nav2d_builder_destroy(_handle);
        _handle = 0;
    }

    private void ThrowIfDisposed()
    {
        if (_handle == 0)
            throw new ObjectDisposedException(nameof(NavMeshBuilder2D));
    }

    private static Vec2 ToNative(Vector2 point) => new() { X = point.X, Y = point.Y };

    private static Vec2[] Points(ReadOnlySpan<Vector2> points, int minimum)
    {
        if (points.Length < minimum)
            throw new ArgumentException($"At least {minimum} points are required.", nameof(points));
        var result = new Vec2[points.Length];
        for (int i = 0; i < points.Length; i++)
        {
            NavigationGuards.RequireFinite(points[i], nameof(points));
            result[i] = ToNative(points[i]);
        }
        return result;
    }

    private static void RequireTrue(byte result, string operation)
    {
        if (!NavigationGuards.ReadBoolByte(result, operation))
            throw new InvalidOperationException(NativeErrors.Describe($"NavMeshBuilder2D.{operation} failed"));
    }
}

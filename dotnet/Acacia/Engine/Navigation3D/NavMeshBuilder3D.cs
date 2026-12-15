#nullable enable
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Text;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Handle-owning wrapper over a native <c>NavMeshBuilder3D</c>. Lets C# callers
/// stage bake input (surfaces, obstacles, area modifiers, off-mesh links) and
/// run single-mesh, incremental-region, or tiled bakes.
/// </summary>
public sealed class NavMeshBuilder3D : IDisposable
{
    private const byte AreaInheritNative = 0xFF;

    private ulong _handle;
    private bool _disposed;

    internal ulong Handle => _handle;

    /// <summary>Allocate a fresh empty builder.</summary>
    public NavMeshBuilder3D()
    {
        ulong handle = NativeMethods.acacia_nav3d_builder_create();
        if (handle == 0)
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to allocate native NavMeshBuilder3D"));
        _handle = handle;
    }

    /// <summary>Append a triangle surface to the builder.</summary>
    public void AddSurface(BakeSurface surface)
    {
        ThrowIfDisposed();
        surface.Validate(nameof(surface));

        ReadOnlySpan<Vector3> vertices = surface.Vertices;
        ReadOnlySpan<uint> indices = surface.Indices;
        var ffiVerts = new Vec3[vertices.Length];
        for (int i = 0; i < vertices.Length; i++)
            ffiVerts[i] = ToVec3(vertices[i]);

        byte nativeAreaId = surface.AreaOverride ?? AreaInheritNative;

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

    /// <summary>Append a cylinder obstacle.</summary>
    public void AddObstacleCylinder(Vector3 baseCenter, float height, float radius)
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
        if (!NavigationGuards.ReadBoolByte(ok, nameof(AddObstacleCylinder)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav3d_builder_add_obstacle_cylinder failed"));
    }

    /// <summary>Append a bake-time area modifier volume.</summary>
    public void AddAreaModifier(BakeAreaModifier modifier)
    {
        ThrowIfDisposed();
        modifier.Validate(nameof(modifier));
        byte ok = NativeMethods.acacia_nav3d_builder_add_area_modifier(
            _handle,
            modifier.Area,
            (byte)modifier.Shape.Kind,
            ToVec3(modifier.Shape.HalfExtents),
            modifier.Shape.Radius,
            ToVec3(modifier.TransformPos),
            ToQuat(modifier.TransformRot));
        if (!NavigationGuards.ReadBoolByte(ok, nameof(AddAreaModifier)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav3d_builder_add_area_modifier failed"));
    }

    /// <summary>Append an off-mesh link to the builder.</summary>
    public void AddOffMeshLink(OffMeshLink link)
    {
        ThrowIfDisposed();
        NavigationGuards.RequireFinite(link.Start, nameof(link));
        NavigationGuards.RequireFinite(link.End, nameof(link));
        NavigationGuards.RequireAreaIndex(link.Area, nameof(link));
        NavigationGuards.RequirePositive(link.Width, nameof(link));
        string tag = link.Tag ?? string.Empty;
        byte[] tagBytes = tag.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(tag);
        unsafe
        {
            fixed (byte* tagPtr = tagBytes)
            {
                byte ok = NativeMethods.acacia_nav3d_builder_add_off_mesh_link(
                    _handle,
                    ToVec3(link.Start),
                    ToVec3(link.End),
                    link.Width,
                    link.Bidirectional ? (byte)1 : (byte)0,
                    link.Area,
                    (IntPtr)tagPtr,
                    (uint)tagBytes.Length);
                if (!NavigationGuards.ReadBoolByte(ok, nameof(AddOffMeshLink)))
                    throw new InvalidOperationException(
                        NativeErrors.Describe("acacia_nav3d_builder_add_off_mesh_link failed"));
            }
        }
    }

    /// <summary>Clear the builder's staged input without destroying the handle.</summary>
    public void Clear()
    {
        ThrowIfDisposed();
        byte ok = NativeMethods.acacia_nav3d_builder_clear(_handle);
        if (!NavigationGuards.ReadBoolByte(ok, nameof(Clear)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav3d_builder_clear failed"));
    }

    /// <summary>
    /// Bake this builder's staged input into a single-mesh 3D navmesh and load
    /// it into <see cref="NavigationWorld3D"/> for <paramref name="agentTypeId"/>.
    /// </summary>
    public void Bake(uint agentTypeId, NavMeshBakeSettings3D settings)
    {
        ThrowIfDisposed();
        RequireBakeSettings(settings, nameof(settings));
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav3d_builder_bake(_handle, settings.ToNative(), agentTypeId),
            $"NavMeshBuilder3D.{nameof(Bake)} failed");
    }

    /// <summary>
    /// Incrementally rebake polygons overlapping <paramref name="dirtyBounds"/>
    /// on the navmesh currently loaded for <paramref name="agentTypeId"/>.
    /// </summary>
    public void RebakeRegion(uint agentTypeId, NavMeshBakeSettings3D settings, Aabb3D dirtyBounds)
    {
        ThrowIfDisposed();
        RequireBakeSettings(settings, nameof(settings));
        NavigationGuards.RequireFinite(dirtyBounds.Min, nameof(dirtyBounds));
        NavigationGuards.RequireFinite(dirtyBounds.Max, nameof(dirtyBounds));
        if (dirtyBounds.IsEmpty)
            throw new ArgumentException("dirtyBounds must not be empty.", nameof(dirtyBounds));
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav3d_builder_rebake_region(
                _handle,
                settings.ToNative(),
                agentTypeId,
                ToVec3(dirtyBounds.Min),
                ToVec3(dirtyBounds.Max)),
            $"NavMeshBuilder3D.{nameof(RebakeRegion)} failed");
    }

    /// <summary>
    /// Bake this builder's staged input into a tile-aware navmesh. The caller
    /// owns the returned mesh and must dispose it.
    /// </summary>
    public TiledNavMesh BakeTiled(
        float tileSize,
        uint agentTypeId,
        NavMeshBakeSettings3D settings)
    {
        ThrowIfDisposed();
        NavigationGuards.RequirePositive(tileSize, nameof(tileSize));
        RequireBakeSettings(settings, nameof(settings));

        ulong iterHandle = NativeMethods.acacia_nav3d_builder_bake_tiled(
            _handle,
            settings.ToNative(),
            tileSize,
            agentTypeId);
        if (iterHandle == 0)
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav3d_builder_bake_tiled returned 0"));

        TiledNavMesh? mesh = null;
        try
        {
            int count = NativeMethods.acacia_nav3d_bake_tiled_count(iterHandle);
            if (count < 0)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"acacia_nav3d_bake_tiled_count returned {count}"));

            mesh = new TiledNavMesh(tileSize, agentTypeId);
            for (uint i = 0; i < (uint)count; i++)
            {
                int x = 0;
                int z = 0;
                uint byteLen = 0;
                byte ok;
                unsafe
                {
                    ok = NativeMethods.acacia_nav3d_bake_tiled_get_tile(
                        iterHandle,
                        i,
                        (IntPtr)(&x),
                        (IntPtr)(&z),
                        (IntPtr)(&byteLen));
                }
                if (!NavigationGuards.ReadBoolByte(ok, nameof(NativeMethods.acacia_nav3d_bake_tiled_get_tile)))
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"acacia_nav3d_bake_tiled_get_tile failed at index {i}"));

                var buffer = new byte[byteLen];
                int written;
                unsafe
                {
                    fixed (byte* bufPtr = buffer)
                    {
                        written = NativeMethods.acacia_nav3d_bake_tiled_copy_bytes(
                            iterHandle,
                            i,
                            (IntPtr)bufPtr,
                            byteLen);
                    }
                }
                if (written < 0 || (uint)written != byteLen)
                    throw new InvalidOperationException(
                        NativeErrors.Describe(
                            $"acacia_nav3d_bake_tiled_copy_bytes failed at index {i} (rc={written})"));

                using var tile = NavMeshTile.FromBytes(buffer);
                mesh.LoadTile(tile);
            }

            var result = mesh;
            mesh = null;
            return result;
        }
        finally
        {
            NativeMethods.acacia_nav3d_bake_tiled_destroy(iterHandle);
            mesh?.Dispose();
        }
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

    private static Quat ToQuat(Quaternion q) => new() { X = q.X, Y = q.Y, Z = q.Z, W = q.W };

    internal static void RequireBakeSettings(NavMeshBakeSettings3D settings, string name)
    {
        NavigationGuards.RequirePositive(settings.CellSize, name);
        NavigationGuards.RequirePositive(settings.CellHeight, name);
        NavigationGuards.RequireNonNegative(settings.MaxEdgeLength, name);
        NavigationGuards.RequireNonNegative(settings.MaxSimplificationError, name);
        if (settings.MaxVertsPerPoly < 3 || settings.MaxVertsPerPoly > 6)
            throw new ArgumentOutOfRangeException(
                name,
                settings.MaxVertsPerPoly,
                "MaxVertsPerPoly must be between 3 and 6.");
        NavigationGuards.RequireNonNegative(settings.DetailSampleDistance, name);
        NavigationGuards.RequireNonNegative(settings.DetailSampleMaxError, name);
    }
}

/// <summary>Settings used by the 3D navmesh bake pipeline.</summary>
public struct NavMeshBakeSettings3D
{
    public float CellSize;
    public float CellHeight;
    public uint MinRegionArea;
    public uint MergeRegionArea;
    public float MaxEdgeLength;
    public float MaxSimplificationError;
    public byte MaxVertsPerPoly;
    public float DetailSampleDistance;
    public float DetailSampleMaxError;
    public bool TwoSidedSurfaces;

    /// <summary>Settings matching Rust's <c>NavMeshBakeSettings3D::default</c>.</summary>
    public static NavMeshBakeSettings3D Default => new()
    {
        CellSize = 0.3f,
        CellHeight = 0.2f,
        MinRegionArea = 8,
        MergeRegionArea = 20,
        MaxEdgeLength = 12.0f,
        MaxSimplificationError = 1.3f,
        MaxVertsPerPoly = 6,
        DetailSampleDistance = 6.0f,
        DetailSampleMaxError = 1.0f,
        TwoSidedSurfaces = false,
    };

    internal readonly FfiNavMeshBakeSettings3D ToNative() => new()
    {
        CellSize = CellSize,
        CellHeight = CellHeight,
        MinRegionArea = MinRegionArea,
        MergeRegionArea = MergeRegionArea,
        MaxEdgeLength = MaxEdgeLength,
        MaxSimplificationError = MaxSimplificationError,
        MaxVertsPerPoly = MaxVertsPerPoly,
        DetailSampleDistance = DetailSampleDistance,
        DetailSampleMaxError = DetailSampleMaxError,
        TwoSidedSurfaces = TwoSidedSurfaces ? (byte)1 : (byte)0,
    };
}

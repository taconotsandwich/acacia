#nullable enable

using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// A script-owned runtime mesh stored in the engine's runtime mesh registry
/// without entering the asset server. Assign a <see cref="MeshRef"/> created
/// from this mesh to <see cref="MeshFilter.Mesh"/> to render it; call
/// <see cref="Update(in MeshData)"/> to replace geometry in place and
/// <see cref="Dispose"/> to release CPU and GPU buffers.
/// </summary>
public sealed class RuntimeMesh : IDisposable
{
    private readonly ulong _handle;
    private readonly bool _ownsHandle;
    private int _disposed;

    /// <summary>
    /// Create a runtime mesh from <paramref name="data"/>. The engine derives
    /// the vertex format, computes local bounds, generates tangents when
    /// normals and UVs are supplied without explicit tangents, and uploads
    /// buffers on first draw.
    /// </summary>
    /// <exception cref="ArgumentException">
    /// The vertex data violates the <see cref="MeshData"/> contract.
    /// </exception>
    /// <exception cref="RuntimeMeshException">
    /// The engine refused the creation.
    /// </exception>
    public unsafe RuntimeMesh(in MeshData data)
    {
        MeshData.Validate(in data, nameof(data));

        ulong handle = 0;
        StatusCode status = UploadCreate(in data, &handle);
        RuntimeMeshException.ThrowIfFailed(status, "RuntimeMesh creation failed");

        _handle = handle;
        _ownsHandle = true;
    }

    private RuntimeMesh(ulong handle, bool ownsHandle)
    {
        _handle = handle;
        _ownsHandle = ownsHandle;
    }

    /// <summary>
    /// The native handle, kept after <see cref="Dispose"/> so a
    /// <see cref="MeshRef"/> made from a disposed mesh names a stale entry
    /// rather than nothing.
    /// </summary>
    internal ulong LastHandle => _handle;

    internal static RuntimeMesh WrapBorrowed(ulong handle) => new(handle, ownsHandle: false);

    /// <summary>Number of vertices in this mesh.</summary>
    public int VertexCount => (int)ReadInfo().VertexCount;

    /// <summary>Number of indices in this mesh.</summary>
    public int IndexCount => (int)ReadInfo().IndexCount;

    /// <summary>Local-space axis-aligned bounding box of this mesh.</summary>
    public Aabb3D Bounds
    {
        get
        {
            FfiRuntimeMeshInfo info = ReadInfo();
            var min = new Vector3(info.BoundsMinX, info.BoundsMinY, info.BoundsMinZ);
            var max = new Vector3(info.BoundsMaxX, info.BoundsMaxY, info.BoundsMaxZ);
            return Aabb3D.FromMinMax(min, max);
        }
    }

    /// <summary>
    /// Replace the geometry of this runtime mesh in place. Renderers referencing
    /// this mesh pick up the new geometry and bounds on the next frame.
    /// </summary>
    /// <exception cref="ObjectDisposedException">This mesh is disposed.</exception>
    /// <exception cref="ArgumentException">
    /// The vertex data violates the <see cref="MeshData"/> contract.
    /// </exception>
    /// <exception cref="RuntimeMeshException">
    /// The engine refused the update.
    /// </exception>
    public unsafe void Update(in MeshData data)
    {
        ThrowIfDisposed();
        MeshData.Validate(in data, nameof(data));

        StatusCode status = UploadUpdate(_handle, in data);
        RuntimeMeshException.ThrowIfFailed(status, "RuntimeMesh update failed");
    }

    /// <summary>Release CPU geometry and any cached GPU buffers.</summary>
    public void Dispose()
    {
        Free();
        GC.SuppressFinalize(this);
    }

    ~RuntimeMesh()
    {
        try
        {
            Free();
        }
        catch { }
    }

    private void Free()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0 && _ownsHandle)
            NativeMethods.acacia_runtime_mesh_destroy(_handle);
    }

    private unsafe FfiRuntimeMeshInfo ReadInfo()
    {
        ThrowIfDisposed();
        FfiRuntimeMeshInfo info;
        StatusCode status = NativeMethods.acacia_runtime_mesh_get_info(_handle, (nint)(&info));
        RuntimeMeshException.ThrowIfFailed(status, "Failed to read RuntimeMesh info");
        return info;
    }

    private void ThrowIfDisposed()
    {
        if (Volatile.Read(ref _disposed) != 0)
            throw new ObjectDisposedException(nameof(RuntimeMesh));
    }

    private static unsafe StatusCode UploadCreate(in MeshData data, ulong* outHandle)
    {
        fixed (Vector3* positions = data.Positions)
        fixed (Vector3* normals = data.Normals)
        fixed (Vector2* uvs = data.UVs)
        fixed (Vector4* colors = data.Colors)
        fixed (Vector4* tangents = data.Tangents)
        fixed (uint* indices = data.Indices)
        {
            return NativeMethods.acacia_runtime_mesh_create(
                (nint)positions,
                (uint)data.Positions.Length,
                (nint)normals,
                (uint)data.Normals.Length,
                (nint)uvs,
                (uint)data.UVs.Length,
                (nint)colors,
                (uint)data.Colors.Length,
                (nint)tangents,
                (uint)data.Tangents.Length,
                (nint)indices,
                (uint)data.Indices.Length,
                (nint)outHandle
            );
        }
    }

    private static unsafe StatusCode UploadUpdate(ulong handle, in MeshData data)
    {
        fixed (Vector3* positions = data.Positions)
        fixed (Vector3* normals = data.Normals)
        fixed (Vector2* uvs = data.UVs)
        fixed (Vector4* colors = data.Colors)
        fixed (Vector4* tangents = data.Tangents)
        fixed (uint* indices = data.Indices)
        {
            return NativeMethods.acacia_runtime_mesh_update(
                handle,
                (nint)positions,
                (uint)data.Positions.Length,
                (nint)normals,
                (uint)data.Normals.Length,
                (nint)uvs,
                (uint)data.UVs.Length,
                (nint)colors,
                (uint)data.Colors.Length,
                (nint)tangents,
                (uint)data.Tangents.Length,
                (nint)indices,
                (uint)data.Indices.Length
            );
        }
    }
}

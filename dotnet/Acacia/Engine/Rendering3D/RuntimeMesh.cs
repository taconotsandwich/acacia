#nullable enable

using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// A script-owned runtime mesh stored in the engine's runtime mesh registry
/// without entering the asset server. Assign a <see cref="MeshRef"/> created
/// from this mesh to <see cref="MeshFilter.Mesh"/> to render it; call
/// <see cref="Update(in MeshData)"/> to replace geometry in place and
/// <see cref="Dispose"/> or <see cref="Destroy"/> to release CPU and GPU
/// buffers.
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
    /// <exception cref="InvalidOperationException">
    /// The native runtime mesh registry rejected the creation.
    /// </exception>
    public unsafe RuntimeMesh(in MeshData data)
    {
        MeshData.Validate(in data, nameof(data));

        ulong handle = 0;
        StatusCode status = UploadCreate(in data, &handle);
        if (status == StatusCode.InvalidArgument)
            throw new ArgumentException(NativeErrors.Describe("RuntimeMesh creation failed", status), nameof(data));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("RuntimeMesh creation failed", status));

        _handle = handle;
        _ownsHandle = true;
    }

    private RuntimeMesh(ulong handle, bool ownsHandle)
    {
        _handle = handle;
        _ownsHandle = ownsHandle;
    }

    /// <summary>
    /// The native handle, kept after <see cref="Destroy"/> so a
    /// <see cref="MeshRef"/> made from a destroyed mesh names a stale entry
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
    /// <exception cref="ObjectDisposedException">This mesh has been destroyed.</exception>
    /// <exception cref="ArgumentException">
    /// The vertex data violates the <see cref="MeshData"/> contract.
    /// </exception>
    /// <exception cref="InvalidOperationException">
    /// The native runtime mesh registry rejected the update.
    /// </exception>
    public unsafe void Update(in MeshData data)
    {
        ThrowIfDisposed();
        MeshData.Validate(in data, nameof(data));

        StatusCode status = UploadUpdate(_handle, in data);
        if (status == StatusCode.InvalidArgument)
            throw new ArgumentException(NativeErrors.Describe("RuntimeMesh update failed", status), nameof(data));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("RuntimeMesh update failed", status));
    }

    /// <summary>Release CPU geometry and any cached GPU buffers.</summary>
    [NoRustTwin("Explicit C# release alongside IDisposable.Dispose; Rust releases on Drop.")]
    public void Destroy()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0 && _ownsHandle)
            NativeMethods.acacia_runtime_mesh_destroy(_handle);
    }

    public void Dispose()
    {
        Destroy();
        GC.SuppressFinalize(this);
    }

    ~RuntimeMesh()
    {
        try
        {
            Destroy();
        }
        catch { }
    }

    private unsafe FfiRuntimeMeshInfo ReadInfo()
    {
        ThrowIfDisposed();
        FfiRuntimeMeshInfo info;
        StatusCode status = NativeMethods.acacia_runtime_mesh_get_info(_handle, (nint)(&info));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Failed to read RuntimeMesh info", status));
        return info;
    }

    private void ThrowIfDisposed()
    {
        if (Volatile.Read(ref _disposed) != 0)
            throw new ObjectDisposedException(nameof(RuntimeMesh));
    }

    private static unsafe StatusCode UploadCreate(in MeshData data, ulong* outHandle)
    {
        Span<float> colorBuffer =
            data.Colors.Length == 0
                ? Span<float>.Empty
                : (
                    data.Colors.Length <= 256
                        ? stackalloc float[data.Colors.Length * 4]
                        : new float[data.Colors.Length * 4]
                );
        CopyColors(data.Colors, colorBuffer);

        fixed (Vector3* positions = data.Positions)
        fixed (Vector3* normals = data.Normals)
        fixed (Vector2* uvs = data.UVs)
        fixed (float* colors = colorBuffer)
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
        Span<float> colorBuffer =
            data.Colors.Length == 0
                ? Span<float>.Empty
                : (
                    data.Colors.Length <= 256
                        ? stackalloc float[data.Colors.Length * 4]
                        : new float[data.Colors.Length * 4]
                );
        CopyColors(data.Colors, colorBuffer);

        fixed (Vector3* positions = data.Positions)
        fixed (Vector3* normals = data.Normals)
        fixed (Vector2* uvs = data.UVs)
        fixed (float* colors = colorBuffer)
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

    private static void CopyColors(ReadOnlySpan<Color> colors, Span<float> dst)
    {
        for (int i = 0; i < colors.Length; i++)
        {
            Color c = colors[i];
            dst[i * 4] = c.R;
            dst[i * 4 + 1] = c.G;
            dst[i * 4 + 2] = c.B;
            dst[i * 4 + 3] = c.A;
        }
    }
}

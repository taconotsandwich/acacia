using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

/// <summary>
/// CPU-side vertex data for a script-created mesh asset, passed by reference to
/// <see cref="Mesh.Create"/> and <see cref="Mesh.Update"/>. The engine derives
/// the vertex format from which channels are present, computes bounds, encodes
/// the data, and uploads it for rendering.
/// </summary>
/// <remarks>
/// <para><see cref="Positions"/> and <see cref="Indices"/> are required.
/// <see cref="Indices"/> is a triangle list; counter-clockwise winding is the
/// front face. Each optional channel must be either empty or exactly
/// <see cref="Positions"/>.Length long.</para>
/// <para>This is a <c>ref struct</c> so the spans can point at stack or pooled
/// memory without copying; it must not be stored or boxed.</para>
/// </remarks>
public readonly ref struct MeshData
{
    /// <summary>Vertex positions in local space. Required and non-empty.</summary>
    public ReadOnlySpan<Vector3> Positions { get; init; }

    /// <summary>Triangle-list indices into <see cref="Positions"/>. Required, a
    /// multiple of three, counter-clockwise = front face.</summary>
    public ReadOnlySpan<uint> Indices { get; init; }

    /// <summary>Per-vertex normals. Optional: empty or <see cref="Positions"/>.Length.</summary>
    public ReadOnlySpan<Vector3> Normals { get; init; }

    /// <summary>Per-vertex texture coordinates. Optional: empty or <see cref="Positions"/>.Length.</summary>
    public ReadOnlySpan<Vector2> Uvs { get; init; }

    /// <summary>Per-vertex colors. Optional: empty or <see cref="Positions"/>.Length.</summary>
    public ReadOnlySpan<Color> Colors { get; init; }
}

/// <summary>
/// Creates, updates, and releases renderable mesh assets at runtime from
/// script-supplied vertex data, without any authored asset on disk. Geometry is
/// encoded and registered with the asset server natively; the returned
/// <see cref="AssetRef{MeshAsset}"/> can be assigned to a
/// <c>MeshFilter3D.Mesh</c> and renders like any imported mesh.
/// </summary>
public static class Mesh
{
    /// <summary>
    /// Create a mesh asset from <paramref name="data"/>. The engine mints a new
    /// asset id, computes bounds, and registers the geometry.
    /// </summary>
    /// <exception cref="ArgumentException">The vertex data violates the
    /// <see cref="MeshData"/> contract (empty positions, empty or non-triangular
    /// indices, an out-of-range index, or a mismatched optional channel).</exception>
    /// <exception cref="InvalidOperationException">The native asset server
    /// rejected the registration.</exception>
    public static unsafe AssetRef<MeshAsset> Create(in MeshData data)
    {
        Validate(data);

        var id = AssetId.From(Guid.NewGuid());
        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(id.Value, new Span<byte>(idBytes, 16));

        StatusCode status = Upload(idBytes, data, isUpdate: false);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Mesh creation failed", status));

        return AssetRef<MeshAsset>.From(id);
    }

    /// <summary>
    /// Replace the geometry of an existing mesh asset in place. The asset is
    /// re-encoded and reloaded, so any renderer referencing it picks up the new
    /// geometry and bounds on the next frame.
    /// </summary>
    /// <exception cref="ArgumentException">The reference is empty or the vertex
    /// data violates the <see cref="MeshData"/> contract.</exception>
    /// <exception cref="InvalidOperationException">The id is not registered
    /// (e.g. it was released) or the native reload failed.</exception>
    public static unsafe void Update(AssetRef<MeshAsset> mesh, in MeshData data)
    {
        if (mesh.IsEmpty)
            throw new ArgumentException("Cannot update an empty mesh reference.", nameof(mesh));
        Validate(data);

        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(mesh.Id.Value, new Span<byte>(idBytes, 16));

        StatusCode status = Upload(idBytes, data, isUpdate: true);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Mesh update failed", status));
    }

    /// <summary>
    /// Release a mesh asset: evict its CPU and GPU data. The caller must detach
    /// the mesh from any renderer first; using <paramref name="mesh"/> after
    /// release (for <see cref="Update"/> or as a renderer mesh) fails loudly.
    /// </summary>
    /// <exception cref="ArgumentException">The reference is empty.</exception>
    /// <exception cref="InvalidOperationException">The id is not registered.</exception>
    public static unsafe void Release(AssetRef<MeshAsset> mesh)
    {
        if (mesh.IsEmpty)
            throw new ArgumentException("Cannot release an empty mesh reference.", nameof(mesh));

        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(mesh.Id.Value, new Span<byte>(idBytes, 16));

        StatusCode status = NativeMethods.acacia_mesh_release((nint)idBytes);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Mesh release failed", status));
    }

    private static void Validate(in MeshData data)
    {
        int vertexCount = data.Positions.Length;
        if (vertexCount == 0)
            throw new ArgumentException("MeshData.Positions must be non-empty.", nameof(data));
        if (data.Indices.Length == 0)
            throw new ArgumentException("MeshData.Indices must be non-empty.", nameof(data));
        if (data.Indices.Length % 3 != 0)
            throw new ArgumentException("MeshData.Indices length must be a multiple of 3.", nameof(data));

        foreach (uint index in data.Indices)
        {
            if (index >= (uint)vertexCount)
                throw new ArgumentException(
                    $"MeshData.Indices contains {index}, out of range for {vertexCount} vertices.",
                    nameof(data));
        }

        if (data.Normals.Length != 0 && data.Normals.Length != vertexCount)
            throw new ArgumentException(
                "MeshData.Normals must be empty or match the vertex count.", nameof(data));
        if (data.Uvs.Length != 0 && data.Uvs.Length != vertexCount)
            throw new ArgumentException(
                "MeshData.Uvs must be empty or match the vertex count.", nameof(data));
        if (data.Colors.Length != 0 && data.Colors.Length != vertexCount)
            throw new ArgumentException(
                "MeshData.Colors must be empty or match the vertex count.", nameof(data));
    }

    /// <summary>
    /// Pin the validated channels and call the native create or update entry.
    /// Color is copied into a contiguous float buffer rather than reinterpreting
    /// the managed <see cref="Color"/> layout. The native side expects a
    /// position/normal triple as three contiguous floats and a UV pair as two,
    /// which is exactly the layout of <see cref="Vector3"/> and
    /// <see cref="Vector2"/>.
    /// </summary>
    private static unsafe StatusCode Upload(byte* idBytes, in MeshData data, bool isUpdate)
    {
        Span<float> colorBuffer = data.Colors.Length == 0
            ? Span<float>.Empty
            : (data.Colors.Length <= 256
                ? stackalloc float[data.Colors.Length * 4]
                : new float[data.Colors.Length * 4]);
        for (int i = 0; i < data.Colors.Length; i++)
        {
            Color c = data.Colors[i];
            colorBuffer[i * 4] = c.R;
            colorBuffer[i * 4 + 1] = c.G;
            colorBuffer[i * 4 + 2] = c.B;
            colorBuffer[i * 4 + 3] = c.A;
        }

        fixed (Vector3* positions = data.Positions)
        fixed (Vector3* normals = data.Normals)
        fixed (Vector2* uvs = data.Uvs)
        fixed (uint* indices = data.Indices)
        fixed (float* colors = colorBuffer)
        {
            nint assetId = (nint)idBytes;
            nint positionsPtr = (nint)positions;
            uint vertexCount = (uint)data.Positions.Length;
            nint normalsPtr = (nint)normals;
            uint normalCount = (uint)data.Normals.Length;
            nint uvsPtr = (nint)uvs;
            uint uvCount = (uint)data.Uvs.Length;
            nint colorsPtr = (nint)colors;
            uint colorCount = (uint)data.Colors.Length;
            nint indicesPtr = (nint)indices;
            uint indexCount = (uint)data.Indices.Length;

            return isUpdate
                ? NativeMethods.acacia_mesh_update_from_data(
                    assetId, positionsPtr, vertexCount, normalsPtr, normalCount,
                    uvsPtr, uvCount, colorsPtr, colorCount, indicesPtr, indexCount)
                : NativeMethods.acacia_mesh_create_from_data(
                    assetId, positionsPtr, vertexCount, normalsPtr, normalCount,
                    uvsPtr, uvCount, colorsPtr, colorCount, indicesPtr, indexCount);
        }
    }
}

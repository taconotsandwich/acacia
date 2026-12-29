using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// CPU-side vertex data for a script-created <see cref="RuntimeMesh"/>, passed
/// by reference to <see cref="RuntimeMesh(in MeshData)"/> and
/// <see cref="RuntimeMesh.Update(in MeshData)"/>. The engine derives the vertex
/// format from which channels are present, computes local bounds, generates
/// tangents when normals and UVs are present without explicit tangents, and
/// uploads geometry for rendering.
/// </summary>
/// <remarks>
/// <para><see cref="Positions"/> and <see cref="Indices"/> are required.
/// <see cref="Indices"/> is a triangle list; counter-clockwise winding is the
/// front face. Each optional channel must be either empty or exactly
/// <see cref="Positions"/>.Length long, and every float component must be
/// finite.</para>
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
    public ReadOnlySpan<Vector2> UVs { get; init; }

    /// <summary>Per-vertex colors, linear and not sRGB. Optional: empty or <see cref="Positions"/>.Length.</summary>
    public ReadOnlySpan<Color> Colors { get; init; }

    /// <summary>
    /// Per-vertex tangents (xyz tangent, w handedness sign). Optional: empty or <see cref="Positions"/>.Length.
    /// </summary>
    public ReadOnlySpan<Vector4> Tangents { get; init; }

    /// <summary>
    /// Compute area-weighted smooth vertex normals from <paramref name="positions"/>
    /// and counter-clockwise triangle-list <paramref name="indices"/> using the
    /// engine's canonical normal generator.
    /// </summary>
    /// <exception cref="ArgumentException">
    /// <paramref name="positions"/> is empty or contains non-finite values, or
    /// <paramref name="indices"/> is empty, not a multiple of three, or contains
    /// an out-of-range index.
    /// </exception>
    public static unsafe Vector3[] GenerateNormals(ReadOnlySpan<Vector3> positions, ReadOnlySpan<uint> indices)
    {
        ValidatePositionsAndIndices(positions, indices, nameof(positions), nameof(indices));

        var normals = new Vector3[positions.Length];
        StatusCode status;
        fixed (Vector3* positionsPtr = positions)
        fixed (uint* indicesPtr = indices)
        fixed (Vector3* normalsPtr = normals)
        {
            status = NativeMethods.acacia_runtime_mesh_generate_normals(
                (nint)positionsPtr,
                (uint)positions.Length,
                (nint)indicesPtr,
                (uint)indices.Length,
                (nint)normalsPtr,
                (uint)normals.Length
            );
        }

        if (status == StatusCode.InvalidArgument)
            throw new ArgumentException(NativeErrors.Describe("Normal generation failed", status));
        NativeErrors.ThrowIfFailed(status, "Normal generation failed");
        return normals;
    }

    internal static void Validate(in MeshData data, string paramName)
    {
        ValidatePositionsAndIndices(data.Positions, data.Indices, paramName, paramName);
        int vertexCount = data.Positions.Length;

        if (data.Normals.Length != 0)
        {
            if (data.Normals.Length != vertexCount)
                throw new ArgumentException("MeshData.Normals must be empty or match the vertex count.", paramName);
            foreach (Vector3 n in data.Normals)
            {
                if (!IsFinite(n))
                    throw new ArgumentException("MeshData.Normals contains a non-finite component.", paramName);
            }
        }

        if (data.UVs.Length != 0)
        {
            if (data.UVs.Length != vertexCount)
                throw new ArgumentException("MeshData.UVs must be empty or match the vertex count.", paramName);
            foreach (Vector2 uv in data.UVs)
            {
                if (!float.IsFinite(uv.X) || !float.IsFinite(uv.Y))
                    throw new ArgumentException("MeshData.UVs contains a non-finite component.", paramName);
            }
        }

        if (data.Colors.Length != 0)
        {
            if (data.Colors.Length != vertexCount)
                throw new ArgumentException("MeshData.Colors must be empty or match the vertex count.", paramName);
            foreach (Color c in data.Colors)
            {
                if (!float.IsFinite(c.R) || !float.IsFinite(c.G) || !float.IsFinite(c.B) || !float.IsFinite(c.A))
                    throw new ArgumentException("MeshData.Colors contains a non-finite component.", paramName);
            }
        }

        if (data.Tangents.Length != 0)
        {
            if (data.Tangents.Length != vertexCount)
                throw new ArgumentException("MeshData.Tangents must be empty or match the vertex count.", paramName);
            foreach (Vector4 t in data.Tangents)
            {
                if (!float.IsFinite(t.X) || !float.IsFinite(t.Y) || !float.IsFinite(t.Z) || !float.IsFinite(t.W))
                    throw new ArgumentException("MeshData.Tangents contains a non-finite component.", paramName);
            }
        }
    }

    internal static void ValidatePositionsAndIndices(
        ReadOnlySpan<Vector3> positions,
        ReadOnlySpan<uint> indices,
        string positionsParam,
        string indicesParam
    )
    {
        int vertexCount = positions.Length;
        if (vertexCount == 0)
            throw new ArgumentException("MeshData.Positions must be non-empty.", positionsParam);
        foreach (Vector3 p in positions)
        {
            if (!IsFinite(p))
                throw new ArgumentException("MeshData.Positions contains a non-finite component.", positionsParam);
        }

        if (indices.Length == 0)
            throw new ArgumentException("MeshData.Indices must be non-empty.", indicesParam);
        if (indices.Length % 3 != 0)
            throw new ArgumentException("MeshData.Indices length must be a multiple of 3.", indicesParam);
        foreach (uint index in indices)
        {
            if (index >= (uint)vertexCount)
                throw new ArgumentException(
                    $"MeshData.Indices contains {index}, out of range for {vertexCount} vertices.",
                    indicesParam
                );
        }
    }

    private static bool IsFinite(Vector3 v) => float.IsFinite(v.X) && float.IsFinite(v.Y) && float.IsFinite(v.Z);
}

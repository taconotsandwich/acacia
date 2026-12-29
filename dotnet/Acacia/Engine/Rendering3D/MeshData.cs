using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering3D;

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
    public ReadOnlySpan<Vector2> UVs { get; init; }

    /// <summary>Per-vertex colors, linear and not sRGB. Optional: empty or <see cref="Positions"/>.Length.</summary>
    public ReadOnlySpan<Color> Colors { get; init; }
}

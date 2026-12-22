#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Triangle surface input for <see cref="NavMeshBuilder3D"/>.
/// Mirrors Rust's <c>BakeSurface</c>.
/// </summary>
public readonly struct BakeSurface
{
    private readonly Vector3[] _vertices;
    private readonly uint[] _indices;

    /// <summary>Triangle vertices in world space.</summary>
    public ReadOnlySpan<Vector3> Vertices => _vertices ?? ReadOnlySpan<Vector3>.Empty;

    /// <summary>Triangle indices (three per triangle).</summary>
    public ReadOnlySpan<uint> Indices => _indices ?? ReadOnlySpan<uint>.Empty;

    /// <summary>Optional area override; <c>null</c> keeps the walkable default.</summary>
    public NavAreaId? AreaOverride { get; }

    public BakeSurface(ReadOnlySpan<Vector3> vertices, ReadOnlySpan<uint> indices, NavAreaId? areaOverride = null)
    {
        if (vertices.IsEmpty)
            throw new ArgumentException("vertices must not be empty.", nameof(vertices));
        if (indices.IsEmpty)
            throw new ArgumentException("indices must not be empty.", nameof(indices));
        NavigationGuards.RequireTriangleIndices(indices, vertices.Length, nameof(indices));
        if (areaOverride.HasValue)
            NavigationGuards.RequireArea(areaOverride.Value, nameof(areaOverride));

        var copiedVertices = new Vector3[vertices.Length];
        for (int i = 0; i < vertices.Length; i++)
        {
            NavigationGuards.RequireFinite(vertices[i], nameof(vertices));
            copiedVertices[i] = vertices[i];
        }

        _vertices = copiedVertices;
        _indices = indices.ToArray();
        AreaOverride = areaOverride;
    }

    internal void Validate(string name)
    {
        if (_vertices is null || _vertices.Length == 0 || _indices is null || _indices.Length == 0)
            throw new ArgumentException("BakeSurface must have non-empty vertices and indices.", name);
    }
}

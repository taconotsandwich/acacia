#nullable enable

namespace Acacia.Engine.Navigation3D;

/// <summary>Why a 3D navmesh bake failed.</summary>
public enum BakeError3D : byte
{
    /// <summary>No input geometry was given.</summary>
    NoGeometry = 0,

    /// <summary>The input holds degenerate triangles or vertices.</summary>
    DegenerateInput = 1,

    /// <summary>A bake setting is out of range.</summary>
    InvalidSettings = 2,

    /// <summary>The agent type is not configured.</summary>
    UnknownAgentType = 3,

    /// <summary>The baker itself failed.</summary>
    InternalError = 4,
}

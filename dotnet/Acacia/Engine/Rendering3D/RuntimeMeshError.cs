#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>Why a <see cref="RuntimeMesh"/> call was refused.</summary>
public enum RuntimeMeshError : byte
{
    /// <summary>The geometry has no positions.</summary>
    EmptyPositions = 0,

    /// <summary>The geometry has no indices.</summary>
    EmptyIndices = 1,

    /// <summary>The number of indices is not a multiple of three.</summary>
    IndicesNotTriangular = 2,

    /// <summary>An index names no vertex.</summary>
    IndexOutOfRange = 3,

    /// <summary>An optional channel has another length than the positions.</summary>
    ChannelLengthMismatch = 4,

    /// <summary>A component of the vertex data is not finite.</summary>
    NonFiniteVertexData = 5,

    /// <summary>The world has no runtime mesh registry.</summary>
    MissingResource = 6,

    /// <summary>The mesh is disposed or was never created.</summary>
    InvalidHandle = 7,
}

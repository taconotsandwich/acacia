#nullable enable

namespace Acacia.Engine.Animation3D;

/// <summary>What looking a parameter up on an animator's graph found.</summary>
internal enum PoseParameterLookup
{
    Found,
    GraphPending,
    Unknown,
}

namespace Acacia.Engine.Navigation3D;

/// <summary>Why the engine refused a call on an off-mesh link.</summary>
public enum OffMeshLinkError : byte
{
    /// <summary>An end of the link has a component that is NaN or infinite.</summary>
    NotFinite = 0,

    /// <summary>The width is NaN, infinite or not positive.</summary>
    InvalidWidth = 1,

    /// <summary>The node is dead or has no off-mesh link.</summary>
    MissingLink = 2,
}

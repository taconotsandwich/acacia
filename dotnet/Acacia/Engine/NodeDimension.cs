namespace Acacia.Engine;

/// <summary>
/// The dimension kind a node is fixed to at creation. A node carries exactly one
/// transform shape forever: <see cref="General"/> has no transform of any kind
/// (a purely logical node), <see cref="D2"/> carries the 2D transform pair, and
/// <see cref="D3"/> carries the 3D transform pair. The kind never changes after
/// creation.
/// </summary>
/// <remarks>
/// The wire codes match the native <c>NodeDimension</c> marker exactly:
/// <see cref="General"/> = 0, <see cref="D2"/> = 1, <see cref="D3"/> = 2.
/// </remarks>
public enum NodeDimension : byte
{
    /// <summary>No transform component of any kind: a script host, manager, or group anchor.</summary>
    General = 0,

    /// <summary>Carries the 2D transform pair.</summary>
    D2 = 1,

    /// <summary>Carries the 3D transform pair.</summary>
    D3 = 2,
}

#nullable enable

namespace Acacia.Engine.Animation3D;

/// <summary>Where a played state's clips start.</summary>
public enum AnimationSync : byte
{
    None = 0,

    /// <summary>At the normalized time the state it leaves had when this update began.</summary>
    NormalizedTime = 1,
}

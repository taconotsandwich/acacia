#nullable enable

namespace Acacia.Engine.Animation3D;

/// <summary>How root motion is applied to the entity.</summary>
public enum RootMotionMode : byte
{
    /// <summary>Root motion is discarded.</summary>
    None = 0,

    /// <summary>Root motion is applied directly to the transform.</summary>
    Transform = 1,

    /// <summary>Root motion is converted to rigidbody velocity via the physics system.</summary>
    Physics = 2,

    /// <summary>Root motion is exposed to scripts; game code handles it.</summary>
    Script = 3,
}

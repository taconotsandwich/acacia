#nullable enable

namespace Acacia.Engine.Animation3D;

/// <summary>What a play does when its state already shows.</summary>
public enum AnimationRestart : byte
{
    /// <summary>Enter it again from its start, fading from the pose it shows.</summary>
    Restart = 0,

    /// <summary>Keep its clock and take over the channel, with no fade.</summary>
    Continue = 1,
}

namespace Acacia.Engine;

/// <summary>
/// The error type a native call was refused with. The engine sends its number, so the values match
/// the ones its exports use.
/// </summary>
internal enum RefusalKind : byte
{
    AnimationPlay = 0,
    GraphInstance = 1,
    MontageSection = 2,
    RagdollTransition = 3,
    AnimationCheckpoint = 4,
    Animator2D = 5,
    SpritePlay = 6,
    RuntimeSkin2D = 7,
    AgentBrain = 8,
    Asset = 9,
}

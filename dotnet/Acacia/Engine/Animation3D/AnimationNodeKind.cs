#nullable enable

namespace Acacia.Engine.Animation3D;

internal enum AnimationNodeKind : byte
{
    Clip = 0,
    Blend = 1,
    BlendSpace1D = 2,
    BlendSpace2D = 3,
    AdditiveBlend = 4,
    LayerBlend = 5,
    PlaybackChannel = 6,
    Select = 7,
    Mirror = 8,
    Inertialize = 9,
    IKTwoBone = 10,
    IKChain = 11,
    LookAt = 12,
    FootPlacement = 13,
    FullBodyIK = 14,
    MotionMatch = 15,
    MontageSlot = 16,
}

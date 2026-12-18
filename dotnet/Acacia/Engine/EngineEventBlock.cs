using Acacia.Engine.Audio;
using Acacia.Engine.Input;
using Acacia.Engine.Physics2D;
using Acacia.Engine.Physics3D;

namespace Acacia.Engine;

internal static class EngineEventBlock
{
    internal const ushort Core = 0x0000;
    internal const ushort Input = 0x0100;
    internal const ushort Physics2D = 0x0200;
    internal const ushort Physics3D = 0x0300;
    internal const ushort Tween = 0x0400;
    internal const ushort UI = 0x0500;
    internal const ushort Animation = 0x0600;
    internal const ushort Audio = 0x0700;
    internal const ushort Particles = 0x0800;
    internal const ushort VideoNet = 0x0900;

    internal const uint AllMask = 0xFFFF_FFFFu;
    internal const uint InputMask = 1u << 1;
    internal const uint TweenMask = 1u << 4;
    internal const uint UIMask = 1u << 5;
    internal const uint NetMask = 1u << 9;
}

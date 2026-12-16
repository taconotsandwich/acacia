#nullable enable

namespace Acacia.Engine.Animation3D;

internal sealed record MotionCandidateSnapshot(
    ulong Frame,
    ushort ClipIndex,
    float Time,
    float Cost,
    IReadOnlyList<float> GroupCosts
);

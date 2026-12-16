#nullable enable

namespace Acacia.Engine.Animation3D;

internal sealed record MotionQuerySnapshot(
    IReadOnlyList<float> Features,
    IReadOnlyList<MotionCandidateSnapshot> Candidates,
    bool Accepted,
    float SecondsSinceQuery
);

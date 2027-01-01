#nullable enable

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationFullBodyIKSolverSettings(
    byte Iterations = 8,
    float MassMultiplier = 1f,
    bool AllowStretch = false,
    float MaxAngle = MathF.PI / 4f,
    float OverRelaxation = 1.3f,
    FullBodyIKRootBehavior RootBehavior = FullBodyIKRootBehavior.PrePull
);

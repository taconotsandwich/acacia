#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record AnimationFootPlacementSettings(
    float RaycastHeight = 1.5f,
    float RaycastDistance = 2f,
    float FootOffset = 0.05f,
    float HipAdjustmentSpeed = 5f,
    float MaxCorrection = 0.5f
);

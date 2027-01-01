using System.Numerics;

namespace Acacia.Engine.Input;

/// <summary>A two-pointer pinch gesture transition recognized on a window during the latest frame.</summary>
public readonly record struct PinchGesture(
    GesturePhase Phase,
    PointerId FirstPointer,
    PointerId SecondPointer,
    Vector2 Center,
    float Scale,
    float RotationRadians
);

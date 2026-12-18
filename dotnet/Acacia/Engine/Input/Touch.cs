using System.Numerics;

namespace Acacia.Engine.Input;

public readonly record struct Touch(
    int FingerId,
    TouchPhase Phase,
    Vector2 Position,
    Vector2 Delta,
    float Pressure,
    float Radius
);

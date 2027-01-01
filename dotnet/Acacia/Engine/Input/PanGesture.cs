using System.Numerics;

namespace Acacia.Engine.Input;

/// <summary>A direct-pointer pan gesture transition recognized on a window during the latest frame.</summary>
public readonly record struct PanGesture(GesturePhase Phase, PointerId Pointer, Vector2 Position, Vector2 Delta);

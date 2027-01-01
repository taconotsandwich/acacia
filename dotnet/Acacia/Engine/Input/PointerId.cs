namespace Acacia.Engine.Input;

/// <summary>
/// Names one pointer on a window: a touch keeps its id from the press to the release, in
/// <see cref="Touch.FingerId"/> and in the gestures it takes part in.
/// </summary>
public readonly record struct PointerId(ulong Value)
{
    /// <summary>The mouse, which is always the same pointer.</summary>
    public static PointerId Mouse => default;
}

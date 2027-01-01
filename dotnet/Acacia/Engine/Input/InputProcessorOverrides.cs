using System.Numerics;

namespace Acacia.Engine.Input;

/// <summary>
/// How one user's values of one action are processed on top of its authored processors: the
/// sensitivity, invert and dead zone settings of an options menu. The authored action map never
/// changes. <c>default</c> scales by one and changes nothing.
/// </summary>
/// <param name="Scale">
/// Multiplies an Axis action's value by X, or a Vector2 action's value per component, after every
/// authored processor. Each component is finite and above zero.
/// </param>
/// <param name="InvertX">
/// Negates an Axis action's value, or a Vector2 action's X, after every authored processor.
/// </param>
/// <param name="InvertY">Negates a Vector2 action's Y, after every authored processor.</param>
/// <param name="Deadzone">
/// Replaces the inner bound of every authored Deadzone and StickDeadzone processor on the action's
/// bindings; a binding with neither keeps none. From zero up to, not including, one.
/// </param>
public readonly record struct InputProcessorOverrides(
    Vector2 Scale,
    bool InvertX = false,
    bool InvertY = false,
    float? Deadzone = null
)
{
    // Null while the scale is one, so the zero value is the one that changes nothing.
    private readonly Vector2? _scale = Scale == Vector2.One ? null : Scale;

    public Vector2 Scale
    {
        get => _scale ?? Vector2.One;
        init => _scale = value == Vector2.One ? null : value;
    }

    public InputProcessorOverrides()
        : this(Vector2.One) { }

    internal FfiInputProcessorOverrides ToNative()
    {
        if (!float.IsFinite(Scale.X) || !float.IsFinite(Scale.Y) || Scale.X <= 0 || Scale.Y <= 0)
            throw new ArgumentOutOfRangeException(nameof(Scale), "Each scale component must be finite and above zero.");
        if (Deadzone is { } deadzone && !(deadzone >= 0 && deadzone < 1))
            throw new ArgumentOutOfRangeException(nameof(Deadzone), "A deadzone must be at least zero and below one.");
        return new()
        {
            ScaleX = Scale.X,
            ScaleY = Scale.Y,
            Deadzone = Deadzone ?? 0,
            InvertX = InvertX ? (byte)1 : (byte)0,
            InvertY = InvertY ? (byte)1 : (byte)0,
            HasDeadzone = Deadzone.HasValue ? (byte)1 : (byte)0,
        };
    }

    internal static InputProcessorOverrides FromNative(in FfiInputProcessorOverrides native) =>
        new(
            new Vector2(native.ScaleX, native.ScaleY),
            native.InvertX != 0,
            native.InvertY != 0,
            native.HasDeadzone != 0 ? native.Deadzone : null
        );
}

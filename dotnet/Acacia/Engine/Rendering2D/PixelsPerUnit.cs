#nullable enable

namespace Acacia.Engine.Rendering2D;

/// <summary>
/// Project-wide conversion from source pixels to 2D world units, always finite and greater than
/// zero. The default is 100.
/// </summary>
public readonly record struct PixelsPerUnit
{
    private const float DefaultValue = 100f;

    // 0 stands for the default, so a zeroed struct is the default.
    private readonly float _value;

    /// <summary>Pixels per world unit of <paramref name="value"/>.</summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="value"/> is not finite and greater than zero.
    /// </exception>
    public PixelsPerUnit(float value)
    {
        if (!float.IsFinite(value) || value <= 0f)
            throw new ArgumentOutOfRangeException(
                nameof(value),
                value,
                "Pixels per unit must be finite and greater than zero."
            );
        _value = value == DefaultValue ? 0f : value;
    }

    /// <summary>Number of source pixels per world unit.</summary>
    public float Value => _value == 0f ? DefaultValue : _value;

    /// <summary>The current project-wide pixels per world unit value.</summary>
    [NoRustTwin("Rust scripts read the PixelsPerUnit resource through ScriptCtx::resource::<PixelsPerUnit>().")]
    public static unsafe PixelsPerUnit Current
    {
        get
        {
            float value = 0.0f;
            StatusCode status = NativeMethods.acacia_pixels_per_unit_get((nint)(&value));
            if (status != StatusCode.Ok)
            {
                throw new InvalidOperationException(
                    NativeErrors.Describe("Failed to read current PixelsPerUnit", status)
                );
            }
            return new PixelsPerUnit(value);
        }
    }
}

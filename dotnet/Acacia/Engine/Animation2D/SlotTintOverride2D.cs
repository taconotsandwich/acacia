#nullable enable
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Animation2D;

/// <summary>
/// Per-slot light and optional dark tint override applied on top of a 2D
/// skeleton slot's animated colors.
/// </summary>
public struct SlotTintOverride2D
{
    private Color? _color;

    /// <summary>Light tint multiplier in unit RGBA range; white in an unset override.</summary>
    public Color Color
    {
        readonly get => _color ?? Color.White;
        set => _color = Unset.Store(value, Color.White);
    }

    /// <summary>Optional two-color dark tint in unit RGBA range.</summary>
    public Color? DarkColor { get; set; }

    public SlotTintOverride2D(Color color, Color? darkColor = null)
    {
        ValidateUnitColor(color, nameof(color));
        if (darkColor is { } dark)
            ValidateUnitColor(dark, nameof(darkColor));
        Color = color;
        DarkColor = darkColor;
    }

    private static void ValidateUnitColor(Color value, string paramName)
    {
        if (
            !float.IsFinite(value.R)
            || !float.IsFinite(value.G)
            || !float.IsFinite(value.B)
            || !float.IsFinite(value.A)
            || value.R < 0f
            || value.R > 1f
            || value.G < 0f
            || value.G > 1f
            || value.B < 0f
            || value.B > 1f
            || value.A < 0f
            || value.A > 1f
        )
        {
            throw new ArgumentOutOfRangeException(
                paramName,
                value,
                $"{paramName} channels must be finite and within [0, 1]."
            );
        }
    }
}

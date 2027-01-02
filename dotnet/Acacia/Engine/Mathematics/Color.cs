using System.Numerics;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Mathematics;

/// <summary>A color with sRGB-encoded red, green and blue and an alpha, each in [0, 1].</summary>
/// <remarks>
/// Light adds up in linear values, not encoded ones: <see cref="ToLinear"/> decodes the color for that,
/// and <see cref="FromLinear"/> encodes the result.
/// </remarks>
[StructLayout(LayoutKind.Sequential)]
public readonly struct Color : IEquatable<Color>
{
    /// <summary>The red channel, sRGB-encoded.</summary>
    public float R { get; }

    /// <summary>The green channel, sRGB-encoded.</summary>
    public float G { get; }

    /// <summary>The blue channel, sRGB-encoded.</summary>
    public float B { get; }

    /// <summary>The alpha: 0 is transparent, 1 opaque.</summary>
    public float A { get; }

    /// <summary>Creates a color from sRGB-encoded channels and an alpha.</summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A channel is outside [0, 1] or NaN.
    /// </exception>
    public Color(float r, float g, float b, float a = 1f)
    {
        R = RuntimeReferenceGuards.RequireUnitInterval(r, nameof(r));
        G = RuntimeReferenceGuards.RequireUnitInterval(g, nameof(g));
        B = RuntimeReferenceGuards.RequireUnitInterval(b, nameof(b));
        A = RuntimeReferenceGuards.RequireUnitInterval(a, nameof(a));
    }

    /// <summary>Solid white (1, 1, 1, 1).</summary>
    public static Color White => new(1f, 1f, 1f);

    /// <summary>Solid black (0, 0, 0, 1).</summary>
    public static Color Black => new(0f, 0f, 0f);

    /// <summary>Solid red (1, 0, 0, 1).</summary>
    public static Color Red => new(1f, 0f, 0f);

    /// <summary>Solid green (0, 1, 0, 1).</summary>
    public static Color Green => new(0f, 1f, 0f);

    /// <summary>Solid blue (0, 0, 1, 1).</summary>
    public static Color Blue => new(0f, 0f, 1f);

    /// <summary>Solid yellow (1, 1, 0, 1).</summary>
    public static Color Yellow => new(1f, 1f, 0f);

    /// <summary>Solid cyan (0, 1, 1, 1).</summary>
    public static Color Cyan => new(0f, 1f, 1f);

    /// <summary>Solid magenta (1, 0, 1, 1).</summary>
    public static Color Magenta => new(1f, 0f, 1f);

    /// <summary>Fully transparent black (0, 0, 0, 0).</summary>
    public static Color Clear => new(0f, 0f, 0f, 0f);

    /// <summary>Decode an sRGB-encoded color to linear-light RGB with alpha in W.</summary>
    public Vector4 ToLinear() => new(DecodeChannel(R), DecodeChannel(G), DecodeChannel(B), A);

    /// <summary>
    /// Encode linear-light RGB back to sRGB. Channels are clamped to [0, 1] first so
    /// out-of-range linear inputs and float rounding stay inside the range <see cref="Color"/> accepts;
    /// NaN becomes 0.
    /// </summary>
    public static Color FromLinear(Vector4 linear) =>
        Clamped(EncodeChannel(linear.X), EncodeChannel(linear.Y), EncodeChannel(linear.Z), linear.W);

    /// <summary>
    /// Interpolates each channel from <paramref name="a"/> to <paramref name="b"/> by <paramref name="t"/>
    /// clamped to [0, 1].
    /// </summary>
    public static Color Lerp(Color a, Color b, float t)
    {
        t = Math.Clamp(t, 0f, 1f);
        return Clamped(
            LerpChannel(a.R, b.R, t),
            LerpChannel(a.G, b.G, t),
            LerpChannel(a.B, b.B, t),
            LerpChannel(a.A, b.A, t)
        );
    }

    /// <summary>
    /// The opaque color of <paramref name="hue"/>, <paramref name="saturation"/> and <paramref name="value"/>,
    /// each in [0, 1] over the sRGB channels; the hue wraps, so 1 is red again.
    /// </summary>
    public static Color FromHsv(float hue, float saturation, float value)
    {
        saturation = Math.Clamp(saturation, 0f, 1f);
        value = Math.Clamp(value, 0f, 1f);
        float sector = (hue - MathF.Floor(hue)) * 6f;
        float chroma = value * saturation;
        float rising = chroma * (1f - MathF.Abs((sector - 2f * MathF.Floor(sector * 0.5f)) - 1f));
        (float r, float g, float b) = (uint)sector switch
        {
            0 => (chroma, rising, 0f),
            1 => (rising, chroma, 0f),
            2 => (0f, chroma, rising),
            3 => (0f, rising, chroma),
            4 => (rising, 0f, chroma),
            _ => (chroma, 0f, rising),
        };
        float floor = value - chroma;
        return Clamped(r + floor, g + floor, b + floor, 1f);
    }

    /// <summary>
    /// Hue, saturation and value of the sRGB channels in X, Y and Z, each in [0, 1]; a gray has hue
    /// and saturation 0.
    /// </summary>
    public Vector3 ToHsv()
    {
        float max = MathF.Max(MathF.Max(R, G), B);
        float min = MathF.Min(MathF.Min(R, G), B);
        float delta = max - min;
        float sector;
        if (delta <= 0f)
            sector = 0f;
        else if (max == R)
        {
            sector = (G - B) / delta;
            if (sector < 0f)
                sector += 6f;
        }
        else if (max == G)
            sector = (B - R) / delta + 2f;
        else
            sector = (R - G) / delta + 4f;
        float saturation = max <= 0f ? 0f : delta / max;
        return new Vector3(sector / 6f, saturation, max);
    }

    /// <summary>The byte color: each channel scaled to [0, 255] and rounded half away from zero.</summary>
    public Color32 ToColor32() => new(ToByte(R), ToByte(G), ToByte(B), ToByte(A));

    private static float LerpChannel(float from, float to, float t) => from + (to - from) * t;

    private static Color Clamped(float r, float g, float b, float a) =>
        new(ClampChannel(r), ClampChannel(g), ClampChannel(b), ClampChannel(a));

    private static float ClampChannel(float channel) => channel > 0f ? MathF.Min(channel, 1f) : 0f;

    private static byte ToByte(float channel) =>
        (byte)MathF.Round(Math.Clamp(channel, 0f, 1f) * 255f, MidpointRounding.AwayFromZero);

    // IEC 61966-2-1 transfer functions, the ones the renderer decodes with. Evaluated in double
    // so a decode/encode round trip stays within one ulp and white stays exactly 1; float math
    // drifts by several ulps and encodes 1 as 0.99999994.
    private static float DecodeChannel(float encoded)
    {
        double c = encoded;
        return (float)(c <= 0.04045 ? c / 12.92 : Math.Pow((c + 0.055) / 1.055, 2.4));
    }

    private static float EncodeChannel(float linear)
    {
        double c = Math.Clamp(linear, 0f, 1f);
        return (float)(c <= 0.0031308 ? c * 12.92 : 1.055 * Math.Pow(c, 1.0 / 2.4) - 0.055);
    }

    public bool Equals(Color other) => R == other.R && G == other.G && B == other.B && A == other.A;

    public override bool Equals(object? obj) => obj is Color c && Equals(c);

    public override int GetHashCode() => HashCode.Combine(R, G, B, A);

    public static bool operator ==(Color a, Color b) => a.Equals(b);

    public static bool operator !=(Color a, Color b) => !a.Equals(b);

    public override string ToString() => $"Color({R:F2}, {G:F2}, {B:F2}, {A:F2})";
}

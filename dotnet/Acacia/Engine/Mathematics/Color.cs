using System.Numerics;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Mathematics;

/// <summary>Represents an RGBA color with floating-point components in the 0-1 range.</summary>
[StructLayout(LayoutKind.Sequential)]
public readonly struct Color : IEquatable<Color>
{
    /// <summary>Red component.</summary>
    public float R { get; }

    /// <summary>Green component.</summary>
    public float G { get; }

    /// <summary>Blue component.</summary>
    public float B { get; }

    /// <summary>Alpha (opacity) component.</summary>
    public float A { get; }

    /// <summary>Creates a color from RGBA float values.</summary>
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
    /// out-of-range linear inputs and float rounding stay inside the range <see cref="Color"/> accepts.
    /// </summary>
    public static Color FromLinear(Vector4 linear) =>
        new(EncodeChannel(linear.X), EncodeChannel(linear.Y), EncodeChannel(linear.Z), Math.Clamp(linear.W, 0f, 1f));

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

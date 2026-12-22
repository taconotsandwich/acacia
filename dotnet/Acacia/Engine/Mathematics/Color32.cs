using System.Globalization;

namespace Acacia.Engine.Mathematics;

/// <summary>Represents an RGBA color with byte components in the 0-255 range.</summary>
public readonly struct Color32 : IEquatable<Color32>
{
    /// <summary>Red component.</summary>
    public byte R { get; }

    /// <summary>Green component.</summary>
    public byte G { get; }

    /// <summary>Blue component.</summary>
    public byte B { get; }

    /// <summary>Alpha (opacity) component.</summary>
    public byte A { get; }

    /// <summary>Creates a color from RGBA byte values.</summary>
    public Color32(byte r, byte g, byte b, byte a = 255)
    {
        R = r;
        G = g;
        B = b;
        A = a;
    }

    /// <summary>The float color: each channel divided by 255.</summary>
    public Color ToColor() => new(R / 255f, G / 255f, B / 255f, A / 255f);

    /// <summary>
    /// Parses <c>RGB</c>, <c>RGBA</c>, <c>RRGGBB</c> or <c>RRGGBBAA</c> hex digits, with or without a
    /// leading <c>#</c>, in either case; alpha is 255 when left out. False for any other text.
    /// </summary>
    public static bool TryFromHex(string hex, out Color32 color)
    {
        ArgumentNullException.ThrowIfNull(hex);
        ReadOnlySpan<char> digits = hex.AsSpan();
        if (digits.Length > 0 && digits[0] == '#')
            digits = digits[1..];
        color = default;
        bool isShort = digits.Length is 3 or 4;
        if (!isShort && digits.Length is not (6 or 8))
            return false;
        int width = isShort ? 1 : 2;
        int count = digits.Length / width;
        Span<byte> channels = [0, 0, 0, 255];
        for (int channel = 0; channel < count; channel++)
        {
            int value = 0;
            for (int i = 0; i < width; i++)
            {
                int nibble = HexValue(digits[channel * width + i]);
                if (nibble < 0)
                    return false;
                value = value * 16 + nibble;
            }

            channels[channel] = (byte)(isShort ? value * 17 : value);
        }

        color = new Color32(channels[0], channels[1], channels[2], channels[3]);
        return true;
    }

    /// <summary><c>#RRGGBBAA</c> in upper-case hex digits.</summary>
    public string ToHex() => string.Create(CultureInfo.InvariantCulture, $"#{R:X2}{G:X2}{B:X2}{A:X2}");

    private static int HexValue(char digit) =>
        digit switch
        {
            >= '0' and <= '9' => digit - '0',
            >= 'a' and <= 'f' => digit - 'a' + 10,
            >= 'A' and <= 'F' => digit - 'A' + 10,
            _ => -1,
        };

    public bool Equals(Color32 other) => R == other.R && G == other.G && B == other.B && A == other.A;

    public override bool Equals(object? obj) => obj is Color32 c && Equals(c);

    public override int GetHashCode() => HashCode.Combine(R, G, B, A);

    public static bool operator ==(Color32 a, Color32 b) => a.Equals(b);

    public static bool operator !=(Color32 a, Color32 b) => !a.Equals(b);

    public override string ToString() => $"Color32({R}, {G}, {B}, {A})";
}

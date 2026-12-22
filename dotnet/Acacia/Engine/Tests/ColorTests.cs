using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ColorTests
{
    private const float Tol = 1e-6f;

    [Fact]
    public void ToLinearAndFromLinear_WhiteBlackAndPrimariesAreExact()
    {
        Assert.Equal(new Vector4(1f, 1f, 1f, 1f), Color.White.ToLinear());
        Assert.Equal(Color.White, Color.FromLinear(new Vector4(1f, 1f, 1f, 1f)));

        Assert.Equal(new Vector4(0f, 0f, 0f, 1f), Color.Black.ToLinear());
        Assert.Equal(Color.Black, Color.FromLinear(new Vector4(0f, 0f, 0f, 1f)));

        Assert.Equal(Vector4.Zero, Color.Clear.ToLinear());
        Assert.Equal(Color.Clear, Color.FromLinear(Vector4.Zero));

        Assert.Equal(new Vector4(1f, 0f, 0f, 1f), Color.Red.ToLinear());
        Assert.Equal(Color.Red, Color.FromLinear(new Vector4(1f, 0f, 0f, 1f)));
    }

    [Fact]
    public void SrgbLinearRoundTrip_PreservesChannelsAndAlpha()
    {
        var samples = new[]
        {
            new Color(0f, 0.02f, 0.04045f, 0.125f),
            new Color(0.04046f, 0.2f, 0.4f, 0.5f),
            new Color(0.5f, 0.6f, 0.8f, 0.75f),
            new Color(0.9f, 0.99f, 1f, 0.9375f),
        };

        foreach (Color color in samples)
        {
            Vector4 linear = color.ToLinear();
            Assert.Equal(color.A, linear.W);

            Color roundTripped = Color.FromLinear(linear);
            Assert.Equal(color.R, roundTripped.R, Tol);
            Assert.Equal(color.G, roundTripped.G, Tol);
            Assert.Equal(color.B, roundTripped.B, Tol);
            Assert.Equal(color.A, roundTripped.A);
        }
    }

    [Fact]
    public void TransferCurve_MatchesIec61966_2_1()
    {
        Color mid = Color.FromLinear(new Vector4(0.5f, 0.5f, 0.5f, 0.5f));
        Assert.Equal(0.7353569f, mid.R, Tol);
        Assert.Equal(0.7353569f, mid.G, Tol);
        Assert.Equal(0.7353569f, mid.B, Tol);
        Assert.Equal(0.5f, mid.A);

        var dark = new Color(0.01292f, 0.02584f, 0.03876f, 0.375f);
        Vector4 linear = dark.ToLinear();
        Assert.Equal(0.001f, linear.X, 1e-7f);
        Assert.Equal(0.002f, linear.Y, 1e-7f);
        Assert.Equal(0.003f, linear.Z, 1e-7f);
        Assert.Equal(0.375f, linear.W);
    }

    [Fact]
    public void FromLinear_ClampsOutOfRangeChannelsAndRejectsNaN()
    {
        Color clamped = Color.FromLinear(new Vector4(-0.25f, 1.5f, float.NegativeInfinity, 2f));
        Assert.Equal(new Color(0f, 1f, 0f, 1f), clamped);

        Color negAlpha = Color.FromLinear(new Vector4(float.PositiveInfinity, -10f, 0f, -0.5f));
        Assert.Equal(new Color(1f, 0f, 0f, 0f), negAlpha);

        Assert.Throws<ArgumentOutOfRangeException>(() => Color.FromLinear(new Vector4(float.NaN, 0f, 0f, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => Color.FromLinear(new Vector4(0f, 0f, 0f, float.NaN)));
    }

    [Fact]
    public void Layout_MatchesCRepresentation()
    {
        Assert.Equal(16, Unsafe.SizeOf<Color>());
        Assert.Equal(16, Marshal.SizeOf<Color>());
        Assert.False(RuntimeHelpers.IsReferenceOrContainsReferences<Color>());

        Color color = new(0.1f, 0.2f, 0.3f, 0.4f);
        ReadOnlySpan<float> channels = MemoryMarshal.Cast<Color, float>(MemoryMarshal.CreateReadOnlySpan(ref color, 1));
        Assert.Equal([0.1f, 0.2f, 0.3f, 0.4f], channels.ToArray());
    }

    [Fact]
    public void Lerp_ClampsItsFactorAndInterpolatesEveryChannel()
    {
        var from = new Color(0f, 0.5f, 1f, 0f);
        var to = new Color(1f, 0.5f, 0f, 1f);
        Assert.Equal(new Color(0.25f, 0.5f, 0.75f, 0.25f), Color.Lerp(from, to, 0.25f));
        Assert.Equal(from, Color.Lerp(from, to, -2f));
        Assert.Equal(to, Color.Lerp(from, to, 3f));
    }

    [Fact]
    public void Hsv_ConvertsPrimariesSecondariesAndGrays()
    {
        (Color Color, Vector3 Hsv)[] cases =
        [
            (Color.Red, new Vector3(0f, 1f, 1f)),
            (Color.Yellow, new Vector3(1f / 6f, 1f, 1f)),
            (Color.Green, new Vector3(2f / 6f, 1f, 1f)),
            (Color.Cyan, new Vector3(3f / 6f, 1f, 1f)),
            (Color.Blue, new Vector3(4f / 6f, 1f, 1f)),
            (Color.Magenta, new Vector3(5f / 6f, 1f, 1f)),
            (new Color(0.5f, 0.5f, 0.5f), new Vector3(0f, 0f, 0.5f)),
            (Color.Black, Vector3.Zero),
        ];
        foreach ((Color color, Vector3 hsv) in cases)
        {
            Assert.True(Vector3.Distance(hsv, color.ToHsv()) < Tol, $"{color} -> {color.ToHsv()}");
            Color back = Color.FromHsv(hsv.X, hsv.Y, hsv.Z);
            Assert.InRange(back.R, color.R - Tol, color.R + Tol);
            Assert.InRange(back.G, color.G - Tol, color.G + Tol);
            Assert.InRange(back.B, color.B - Tol, color.B + Tol);
            Assert.Equal(1f, back.A);
        }
    }

    [Fact]
    public void Hsv_RoundTripsMixedColorsAndWrapsHue()
    {
        Vector3 hsv = new Color(0.2f, 0.7f, 0.4f).ToHsv();
        Assert.InRange(hsv.X, 0.4f - Tol, 0.4f + Tol);
        Assert.InRange(hsv.Y, 0.5f / 0.7f - Tol, 0.5f / 0.7f + Tol);
        Assert.Equal(0.7f, hsv.Z);
        Color back = Color.FromHsv(hsv.X, hsv.Y, hsv.Z);
        Assert.InRange(back.R, 0.2f - Tol, 0.2f + Tol);
        Assert.InRange(back.G, 0.7f - Tol, 0.7f + Tol);
        Assert.InRange(back.B, 0.4f - Tol, 0.4f + Tol);
        Assert.InRange(new Color(0.8f, 0.1f, 0.3f).ToHsv().X, 5f / 6f, 1f);
        Assert.Equal(Color.FromHsv(0.25f, 1f, 1f), Color.FromHsv(1.25f, 1f, 1f));
        Assert.Equal(Color.FromHsv(0.25f, 1f, 1f), Color.FromHsv(-0.75f, 1f, 1f));
        Assert.Equal(Color.Red, Color.FromHsv(0f, 2f, 3f));
    }

    [Fact]
    public void Color32Conversions_RoundHalfAwayFromZero()
    {
        Assert.Equal(new Color32(255, 128, 0, 51), new Color(1f, 0.5f, 0f, 0.2f).ToColor32());
        Assert.Equal(new Color32(0, 255, 64, 255), new Color(0f, 1f, 0.25f, 1f).ToColor32());
        Assert.Equal(new Color(1f, 0.2f, 0f, 0.4f), new Color32(255, 51, 0, 102).ToColor());
        foreach (byte value in new byte[] { 0, 1, 127, 128, 200, 255 })
        {
            var color = new Color32(value, value, value, value);
            Assert.Equal(color, color.ToColor().ToColor32());
        }
    }

    [Fact]
    public void Hex_ParsesEveryLengthWithOrWithoutHash()
    {
        Assert.True(Color32.TryFromHex("#ff8000", out Color32 color));
        Assert.Equal(new Color32(255, 128, 0, 255), color);
        Assert.True(Color32.TryFromHex("FF800040", out color));
        Assert.Equal(new Color32(255, 128, 0, 64), color);
        Assert.True(Color32.TryFromHex("#f80", out color));
        Assert.Equal(new Color32(255, 136, 0, 255), color);
        Assert.True(Color32.TryFromHex("f804", out color));
        Assert.Equal(new Color32(255, 136, 0, 68), color);
        foreach (string bad in new[] { "", "#", "#ff", "#ff800", "#ff8000400", "#gg8000", "ff 800", "#ff800\u00e9" })
            Assert.False(Color32.TryFromHex(bad, out _), bad);
        Assert.Equal("#FF800040", new Color32(255, 128, 0, 64).ToHex());
        var original = new Color32(1, 2, 254, 9);
        Assert.True(Color32.TryFromHex(original.ToHex(), out color));
        Assert.Equal(original, color);
    }
}

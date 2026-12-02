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
}

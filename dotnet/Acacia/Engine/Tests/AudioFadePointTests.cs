using Xunit;

namespace Acacia.Engine.Tests;

public class AudioFadePointTests
{
    [Fact]
    public void AutomationPointsCarrySignedValuesAndFullClockPrecision()
    {
        var point = new AudioAutomationPoint(ulong.MaxValue - 1, -24, FadeShape.SCurve).ToNative();
        Assert.Equal(ulong.MaxValue - 1, point.DspSample);
        Assert.Equal(-24, point.Value);
        Assert.Equal((byte)FadeShape.SCurve, point.Shape);
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioAutomationPoint(0, float.NaN).ToNative());
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioAutomationPoint(0, float.PositiveInfinity).ToNative());
        Assert.Throws<ArgumentOutOfRangeException>(() => new AudioAutomationPoint(0, -1, (FadeShape)255).ToNative());
    }

    [Fact]
    public void InvalidCurvesFailBeforeNativeCalls()
    {
        var voice = new AudioVoice(42);
        var bus = AudioMixer.MasterBus;
        foreach (float volume in new[] { -1f, float.NaN, float.PositiveInfinity })
        {
            var point = new AudioAutomationPoint(0, volume);
            Assert.Throws<ArgumentOutOfRangeException>(() => voice.AddFadePoint(point));
            Assert.Throws<ArgumentOutOfRangeException>(() => bus.SetFadePoints(new[] { point }));
        }
        Assert.Throws<ArgumentOutOfRangeException>(() => bus.AddFadePoint(new AudioAutomationPoint(0, 1, (FadeShape)9)));
        Assert.Throws<ArgumentException>(() => voice.SetFadePoints(new[] { new AudioAutomationPoint(20, 1), new AudioAutomationPoint(20, 0) }));
        Assert.Throws<ArgumentException>(() => bus.SetFadePoints(new[] { new AudioAutomationPoint(20, 1), new AudioAutomationPoint(10, 0) }));
        Assert.Throws<ArgumentOutOfRangeException>(() => voice.SetFadePoints(new AudioAutomationPoint[4097]));
        Assert.Throws<ArgumentOutOfRangeException>(() => bus.RemoveFadePoints(5, 4));
        Assert.Throws<ArgumentOutOfRangeException>(() => voice.RemoveFadePoints(5, 4));
    }

    [Fact]
    public void CurveOperationsRequireAnActiveWorld()
    {
        var voice = new AudioVoice(42);
        var bus = AudioMixer.MasterBus;
        Assert.Throws<InvalidOperationException>(() => voice.FadePoints);
        Assert.Throws<InvalidOperationException>(() => bus.FadePoints);
        Assert.Throws<InvalidOperationException>(() => voice.SetFadePoints(Array.Empty<AudioAutomationPoint>()));
        Assert.Throws<InvalidOperationException>(() => bus.SetFadePoints(new[] { new AudioAutomationPoint(1ul << 40, 0.5f) }));
        Assert.Throws<InvalidOperationException>(() => bus.AddFadePoint(new AudioAutomationPoint(10, 1)));
        Assert.Throws<InvalidOperationException>(() => voice.RemoveFadePoints(0, ulong.MaxValue));
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).AddFadePoint(new AudioAutomationPoint(10, 1)));
    }
}

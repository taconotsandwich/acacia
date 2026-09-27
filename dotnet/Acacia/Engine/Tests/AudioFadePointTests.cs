using Xunit;

namespace Acacia.Engine.Tests;

public class AudioFadePointTests
{
    [Fact]
    public void InvalidCurvesFailBeforeNativeCalls()
    {
        var voice = new AudioVoice(42);
        var bus = AudioMixer.MasterBus;
        foreach (float volume in new[] { -1f, float.NaN, float.PositiveInfinity })
        {
            var point = new AudioFadePoint(0, volume);
            Assert.Throws<ArgumentOutOfRangeException>(() => voice.AddFadePoint(point));
            Assert.Throws<ArgumentOutOfRangeException>(() => bus.SetFadePoints(new[] { point }));
        }
        Assert.Throws<ArgumentOutOfRangeException>(() => bus.AddFadePoint(new AudioFadePoint(0, 1, (FadeShape)9)));
        Assert.Throws<ArgumentException>(() => voice.SetFadePoints(new[] { new AudioFadePoint(20, 1), new AudioFadePoint(20, 0) }));
        Assert.Throws<ArgumentException>(() => bus.SetFadePoints(new[] { new AudioFadePoint(20, 1), new AudioFadePoint(10, 0) }));
        Assert.Throws<ArgumentOutOfRangeException>(() => voice.SetFadePoints(new AudioFadePoint[4097]));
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
        Assert.Throws<InvalidOperationException>(() => voice.SetFadePoints(Array.Empty<AudioFadePoint>()));
        Assert.Throws<InvalidOperationException>(() => bus.SetFadePoints(new[] { new AudioFadePoint(1ul << 40, 0.5f) }));
        Assert.Throws<InvalidOperationException>(() => bus.AddFadePoint(new AudioFadePoint(10, 1)));
        Assert.Throws<InvalidOperationException>(() => voice.RemoveFadePoints(0, ulong.MaxValue));
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).AddFadePoint(new AudioFadePoint(10, 1)));
    }
}

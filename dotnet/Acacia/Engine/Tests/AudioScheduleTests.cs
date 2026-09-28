using Xunit;

namespace Acacia.Engine.Tests;

public class AudioScheduleTests
{
    [Fact]
    public void ScheduledTimeMarshalsAbsoluteAndRetainedBoundaries()
    {
        var absolute = AudioScheduledTime.AtSample(ulong.MaxValue);
        Assert.False(absolute.IsMusical);
        Assert.Equal(ulong.MaxValue, absolute.DspSample);
        var options = FfiAudioPlayOptions.From(new AudioPlayOptions { StartAt = absolute });
        Assert.Equal(ulong.MaxValue, options.StartSample);
        Assert.Equal(1u << 11, options.Flags);
        var schedule = new AudioSchedule(123);
        Assert.True(schedule.Time.IsMusical);
        options = FfiAudioPlayOptions.From(new AudioPlayOptions { StartAt = schedule.Time });
        Assert.Equal(123ul, options.StartSample);
        Assert.Equal((1u << 11) | (1u << 16), options.Flags);
        Assert.Throws<InvalidOperationException>(() => schedule.DspSample);
        Assert.Throws<InvalidOperationException>(() => schedule.Dispose());
        Assert.Throws<ObjectDisposedException>(() => FfiAudioPlayOptions.From(new AudioPlayOptions { StartAt = schedule.Time }));
    }

    [Fact]
    public void ScheduleCreationValidatesBeatsAndReportsUnavailableRuntime()
    {
        foreach (double beat in new[] { double.NaN, double.PositiveInfinity, -1.0 })
            Assert.Throws<ArgumentOutOfRangeException>(() => AudioClock.ScheduleBeat(beat));
        Assert.Throws<ArgumentNullException>(() => AudioScheduledTime.AtBeat(null!));
        Assert.Throws<InvalidOperationException>(() => AudioClock.ScheduleBeat(1));
    }
}

using Acacia.Engine.Audio;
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
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => _ = schedule.DspSample);
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => schedule.Dispose());
        Assert.Throws<ObjectDisposedException>(() =>
            FfiAudioPlayOptions.From(new AudioPlayOptions { StartAt = schedule.Time })
        );
    }

    [Fact]
    public void ScheduleCreationValidatesBeatsAndReportsUnavailableRuntime()
    {
        foreach (double beat in new[] { double.NaN, double.PositiveInfinity, -1.0 })
            Assert.Equal(
                "invalid audio parameter musical schedule: beat must be finite and nonnegative",
                AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => AudioClock.ScheduleBeat(beat)).Message
            );
        Assert.Throws<ArgumentNullException>(() => AudioScheduledTime.AtBeat(null!));
        Assert.Throws<InvalidOperationException>(() => AudioClock.ScheduleBeat(1));
    }

    [Fact]
    public void QuantizedSchedulesRequireAValidGridAndRuntime()
    {
        Assert.Equal(
            "invalid audio parameter musical schedule: quantized schedule requires a musical grid",
            AudioExceptionTests
                .Refused<AudioError.InvalidParameter>(() => AudioClock.ScheduleQuantized(Quantization.Immediate))
                .Message
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioClock.ScheduleQuantized(Quantization.NextBeatMultiple(0))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioClock.ScheduleQuantized(Quantization.NextNoteDivision(0))
        );
        Assert.Throws<InvalidOperationException>(() => AudioClock.ScheduleQuantized(Quantization.NextBeat));
        Assert.Throws<InvalidOperationException>(() =>
            new AudioPlayScope(new AudioPlayOptions { Quantize = Quantization.NextBeat })
        );
        using var immediate = new AudioPlayScope(new AudioPlayOptions { Quantize = Quantization.Immediate });
        Assert.Equal(0u, immediate.Value.Flags);
    }

    [Fact]
    public void InvalidPlaybackOptionsFailBeforeAllocatingAQuantizedSchedule()
    {
        foreach (
            AudioTimeStretchOptions stretch in new[]
            {
                new AudioTimeStretchOptions(0, 0, AudioTimeStretchQuality.Balanced),
                new AudioTimeStretchOptions(1, float.NaN, AudioTimeStretchQuality.Balanced),
            }
        )
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                new AudioPlayScope(new AudioPlayOptions { Quantize = Quantization.NextBeat, TimeStretch = stretch })
            );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new AudioPlayScope(
                new AudioPlayOptions
                {
                    Quantize = Quantization.NextBeat,
                    TimeStretch = new AudioTimeStretchOptions(1, 0, (AudioTimeStretchQuality)255),
                }
            )
        );
    }

    [Fact]
    public void QuantizationExposesKindAndRejectsWrongVariantPayloadAccess()
    {
        Assert.Equal(QuantizationKind.Immediate, Quantization.Immediate.Kind);
        Assert.Equal(QuantizationKind.Immediate, default(Quantization).Kind);
        Assert.Equal(QuantizationKind.NextBeat, Quantization.NextBeat.Kind);
        Assert.Equal(QuantizationKind.NextTick, Quantization.NextTick.Kind);
        Assert.Equal((byte)24, (byte)QuantizationKind.NextNoteDivision);

        Quantization multiple = Quantization.NextBeatMultiple(4);
        Assert.Equal(QuantizationKind.NextBeatMultiple, multiple.Kind);
        Assert.Equal((byte)4, multiple.Multiple);
        Assert.Throws<InvalidOperationException>(() => _ = multiple.Division);

        Quantization division = Quantization.NextNoteDivision(5);
        Assert.Equal(QuantizationKind.NextNoteDivision, division.Kind);
        Assert.Equal((byte)5, division.Division);
        Assert.Throws<InvalidOperationException>(() => _ = division.Multiple);

        Assert.Throws<InvalidOperationException>(() => _ = Quantization.Immediate.Multiple);
        Assert.Throws<InvalidOperationException>(() => _ = Quantization.Immediate.Division);
        Assert.Throws<InvalidOperationException>(() => _ = Quantization.NextBeat.Multiple);
        Assert.Throws<InvalidOperationException>(() => _ = Quantization.NextBeat.Division);
    }
}

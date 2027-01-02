using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioExceptionTests
{
    // One engine error of each variant, as acacia_test_audio_error fails with it.
    private static readonly (AudioError Error, StatusCode Status, string Text)[] Samples =
    [
        (
            new AudioError.MemoryBudget(AudioMemoryCategory.Streams, 64, 16),
            StatusCode.PoolFull,
            "audio memory budget Some(Streams) exceeded: requested 64 bytes, 16 available"
        ),
        (
            new AudioError.UnsupportedFormat("tracker module"),
            StatusCode.InvalidArgument,
            "unsupported audio format: tracker module"
        ),
        (new AudioError.Decode("truncated frame"), StatusCode.InvalidArgument, "decode error: truncated frame"),
        (
            new AudioError.SeekOutOfRange(96, 48),
            StatusCode.InvalidArgument,
            "seek out of range: requested frame 96, total 48"
        ),
        (new AudioError.IO("disk unplugged"), StatusCode.InvalidArgument, "I/O error: disk unplugged"),
        (new AudioError.NoVoiceSlot(), StatusCode.PoolFull, "no voice slot available"),
        (new AudioError.InvalidBus("Ambience"), StatusCode.InvalidArgument, "invalid bus: Ambience"),
        (new AudioError.InvalidClipMetadata(), StatusCode.InvalidArgument, "audio clip has invalid format metadata"),
        (
            new AudioError.TooManyChannels(32, 18),
            StatusCode.InvalidArgument,
            "audio clip has 32 channels; the render limit is 18"
        ),
        (
            new AudioError.SampleRateRatioExceeded(9, 8),
            StatusCode.InvalidArgument,
            "audio clip sample-rate ratio 9.000 exceeds the render limit 8.000"
        ),
        (new AudioError.CommandQueueFull(), StatusCode.PoolFull, "audio command queue full"),
        (
            new AudioError.InvalidParameter("volume", "must be finite"),
            StatusCode.InvalidArgument,
            "invalid audio parameter volume: must be finite"
        ),
        (
            new AudioError.InvalidEvent("unknown concurrency group"),
            StatusCode.InvalidArgument,
            "invalid audio event: unknown concurrency group"
        ),
        (
            new AudioError.InvalidGraph("source graph node 3 pin 'in': not connected"),
            StatusCode.InvalidArgument,
            "source graph node 3 pin 'in': not connected"
        ),
        (new AudioError.Device("no output stream"), StatusCode.InvalidArgument, "audio device error: no output stream"),
        (
            new AudioError.DeviceLost("headphones unplugged"),
            StatusCode.InvalidArgument,
            "audio device lost: headphones unplugged"
        ),
        (
            new AudioError.InputPermission(AudioInputPermission.Denied),
            StatusCode.InvalidArgument,
            "microphone permission is denied"
        ),
    ];

    /// <summary>
    /// Asserts that <paramref name="testCode"/> is refused as its Rust twin refuses it: an
    /// <see cref="AudioException"/> carrying a <typeparamref name="TError"/>.
    /// </summary>
    internal static AudioException Refused<TError>(Action testCode)
        where TError : AudioError
    {
        AudioException thrown = Assert.Throws<AudioException>(testCode);
        Assert.IsType<TError>(thrown.Error);
        return thrown;
    }

    [Fact]
    public void AnEngineAudioErrorIsAnAudioExceptionOfItsVariantAndAnyOtherFailureIsNot()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "audio errors",
                "acacia_test_audio_error",
                "acacia_audio_last_error",
                "acacia_audio_concurrency_remove",
                "acacia_test_tween_audio_voice",
                "acacia_test_world_install"
            )
        )
            return;

        Assert.Equal(typeof(AudioError).GetNestedTypes(), Samples.Select(sample => sample.Error.GetType()));
        for (int code = 0; code < Samples.Length; code++)
        {
            (AudioError error, StatusCode status, string text) = Samples[code];
            StatusCode failed = NativeTestFixtures.acacia_test_audio_error((byte)code);
            Assert.Equal(status, failed);
            AudioException thrown = Assert.Throws<AudioException>(() =>
                AudioInterop.Check(failed, "Audio call failed")
            );
            Assert.Equal(error, thrown.Error);
            Assert.Equal($"Audio call failed: {status} ({text})", thrown.Message);
        }

        // A call that reports failure through its return value has no status to describe.
        Assert.Equal(StatusCode.InvalidArgument, NativeTestFixtures.acacia_test_audio_error(15));
        AudioException lost = Assert.IsType<AudioException>(AudioException.Failure("Audio read failed"));
        Assert.Equal(new AudioError.DeviceLost("headphones unplugged"), lost.Error);
        Assert.Equal("Audio read failed (audio device lost: headphones unplugged)", lost.Message);

        // A failure that is no audio error replaces the message an audio error left. Assert.Throws and
        // Assert.IsType take no derived type, so an AudioException fails them.
        Assert.Equal(StatusCode.PoolFull, NativeTestFixtures.acacia_test_audio_error(5));
        StatusCode refused = NativeTestFixtures.acacia_test_audio_error(byte.MaxValue);
        Assert.Equal(StatusCode.InvalidArgument, refused);
        InvalidOperationException plain = Assert.Throws<InvalidOperationException>(() =>
            AudioInterop.Check(refused, "Audio call failed")
        );
        Assert.Equal("Audio call failed: InvalidArgument (no audio error has this code)", plain.Message);

        // An audio error whose message was already taken is not the error of a later failure.
        Assert.Equal(StatusCode.PoolFull, NativeTestFixtures.acacia_test_audio_error(5));
        Assert.Equal("no voice slot available", NativeErrors.TakeLastError());
        InvalidOperationException later = Assert.IsType<InvalidOperationException>(
            AudioException.Failure("Audio read failed")
        );
        Assert.Equal("Audio read failed", later.Message);

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.NotEqual(0ul, NativeTestFixtures.acacia_test_tween_audio_voice());
            AudioException unknown = Assert.Throws<AudioException>(() => Audio.Audio.RemoveConcurrency("dialogue"));
            Assert.IsType<AudioError.InvalidEvent>(unknown.Error);
            Assert.Equal(
                "Concurrency removal failed: InvalidArgument (invalid audio event: unknown concurrency group)",
                unknown.Message
            );
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.RemoveConcurrency("dialogue"));
    }
}

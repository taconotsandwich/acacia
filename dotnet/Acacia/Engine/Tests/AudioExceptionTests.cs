using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioExceptionTests
{
    // One engine error of each variant, as acacia_test_audio_error fails with it.
    private static readonly (AudioError Error, StatusCode Status, string Text)[] Samples =
    [
        (
            AudioError.MemoryBudget,
            StatusCode.PoolFull,
            "audio memory budget Some(Streams) exceeded: requested 64 bytes, 16 available"
        ),
        (AudioError.UnsupportedFormat, StatusCode.InvalidArgument, "unsupported audio format: tracker module"),
        (AudioError.Decode, StatusCode.InvalidArgument, "decode error: truncated frame"),
        (AudioError.SeekOutOfRange, StatusCode.InvalidArgument, "seek out of range: requested frame 96, total 48"),
        (AudioError.IO, StatusCode.InvalidArgument, "I/O error: disk unplugged"),
        (AudioError.NoVoiceSlot, StatusCode.PoolFull, "no voice slot available"),
        (AudioError.InvalidBus, StatusCode.InvalidArgument, "invalid bus: Ambience"),
        (AudioError.InvalidClipMetadata, StatusCode.InvalidArgument, "audio clip has invalid format metadata"),
        (AudioError.TooManyChannels, StatusCode.InvalidArgument, "audio clip has 32 channels; the render limit is 18"),
        (
            AudioError.SampleRateRatioExceeded,
            StatusCode.InvalidArgument,
            "audio clip sample-rate ratio 9.000 exceeds the render limit 8.000"
        ),
        (AudioError.CommandQueueFull, StatusCode.PoolFull, "audio command queue full"),
        (AudioError.InvalidParameter, StatusCode.InvalidArgument, "invalid audio parameter volume: must be finite"),
        (AudioError.InvalidEvent, StatusCode.InvalidArgument, "invalid audio event: unknown concurrency group"),
        (AudioError.InvalidGraph, StatusCode.InvalidArgument, "source graph node 3 pin 'in': not connected"),
        (AudioError.Device, StatusCode.InvalidArgument, "audio device error: no output stream"),
        (AudioError.DeviceLost, StatusCode.InvalidArgument, "audio device lost: headphones unplugged"),
        (AudioError.InputPermission, StatusCode.InvalidArgument, "microphone permission is denied"),
    ];

    /// <summary>
    /// Asserts that <paramref name="testCode"/> is refused as its Rust twin refuses it: an
    /// <see cref="AudioException"/> carrying <paramref name="error"/>.
    /// </summary>
    internal static AudioException Refused(AudioError error, Action testCode)
    {
        AudioException thrown = Assert.Throws<AudioException>(testCode);
        Assert.Equal(error, thrown.Error);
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

        Assert.Equal(Enum.GetValues<AudioError>(), Samples.Select(sample => sample.Error));
        foreach ((AudioError error, StatusCode status, string text) in Samples)
        {
            StatusCode failed = NativeTestFixtures.acacia_test_audio_error((byte)error);
            Assert.Equal(status, failed);
            AudioException thrown = Assert.Throws<AudioException>(() =>
                AudioInterop.Check(failed, "Audio call failed")
            );
            Assert.Equal(error, thrown.Error);
            Assert.Equal($"Audio call failed: {status} ({text})", thrown.Message);
        }

        // A call that reports failure through its return value has no status to describe.
        Assert.Equal(
            StatusCode.InvalidArgument,
            NativeTestFixtures.acacia_test_audio_error((byte)AudioError.DeviceLost)
        );
        AudioException lost = Assert.IsType<AudioException>(AudioException.Failure("Audio read failed"));
        Assert.Equal(AudioError.DeviceLost, lost.Error);
        Assert.Equal("Audio read failed (audio device lost: headphones unplugged)", lost.Message);

        // A failure that is no audio error replaces the message an audio error left. Assert.Throws and
        // Assert.IsType take no derived type, so an AudioException fails them.
        Assert.Equal(StatusCode.PoolFull, NativeTestFixtures.acacia_test_audio_error((byte)AudioError.NoVoiceSlot));
        StatusCode refused = NativeTestFixtures.acacia_test_audio_error(byte.MaxValue);
        Assert.Equal(StatusCode.InvalidArgument, refused);
        InvalidOperationException plain = Assert.Throws<InvalidOperationException>(() =>
            AudioInterop.Check(refused, "Audio call failed")
        );
        Assert.Equal("Audio call failed: InvalidArgument (no audio error has this code)", plain.Message);

        // An audio error whose message was already taken is not the error of a later failure.
        Assert.Equal(StatusCode.PoolFull, NativeTestFixtures.acacia_test_audio_error((byte)AudioError.NoVoiceSlot));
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
            Assert.Equal(AudioError.InvalidEvent, unknown.Error);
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

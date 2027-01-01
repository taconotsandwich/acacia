using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioTimeStretchTests
{
    [Fact]
    public void EventProcessingRejectsInvalidOptionsBeforeNativeAccess()
    {
        var instance = new AudioEventInstance(42);
        foreach (
            var options in new[]
            {
                new AudioTimeStretchOptions(0, 0, AudioTimeStretchQuality.Balanced),
                new AudioTimeStretchOptions(1, float.NaN, AudioTimeStretchQuality.Balanced),
            }
        )
        {
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => instance.TimeStretch = options);
            var play = new AudioEventPlayOptions { TimeStretch = options };
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => Audio.Audio.PlayEvent(null!, play));
        }
        var quality = new AudioTimeStretchOptions(1, 0, (AudioTimeStretchQuality)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => instance.TimeStretch = quality);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Audio.Audio.PlayEvent(null!, new AudioEventPlayOptions { TimeStretch = quality })
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => instance.Tempo = float.NaN);
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => instance.TransposeSemitones = 25);
        new AudioEventPlayOptions { TimeStretch = new(0.75f, 7, AudioTimeStretchQuality.HighQuality) }.Validate();
    }

    [Fact]
    public void SourceDefaultsRejectInvalidProcessingBeforeNativeAccess()
    {
        var entity = new Entity(1);
        var source2D = new AudioSource2D(entity);
        var source3D = new AudioSource3D(entity);
        foreach (
            var options in new[]
            {
                new AudioTimeStretchOptions(0, 0, AudioTimeStretchQuality.Balanced),
                new AudioTimeStretchOptions(1, float.NaN, AudioTimeStretchQuality.Balanced),
            }
        )
        {
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => source2D.TimeStretch = options);
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => source3D.TimeStretch = options);
        }
        var quality = new AudioTimeStretchOptions(1, 0, (AudioTimeStretchQuality)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => source2D.TimeStretch = quality);
        Assert.Throws<ArgumentOutOfRangeException>(() => source3D.TimeStretch = quality);
    }

    [Fact]
    public void PlayOptionsMarshalIndependentTempoTranspositionAndQuality()
    {
        var defaults = new AudioTimeStretchOptions();
        Assert.Equal(1, defaults.Tempo);
        Assert.Equal(0, defaults.TransposeSemitones);
        Assert.Equal(AudioTimeStretchQuality.Balanced, defaults.Quality);
        var ffi = FfiAudioPlayOptions.From(
            new AudioPlayOptions { TimeStretch = new(0.75f, 7, AudioTimeStretchQuality.HighQuality) }
        );
        Assert.Equal((uint)FfiAudioPlayOptionFlags.TimeStretch, ffi.Flags);
        Assert.Equal(0.75f, ffi.Tempo);
        Assert.Equal(7, ffi.TransposeSemitones);
        Assert.Equal(2, ffi.TimeStretchQuality);
        Assert.Equal(96, Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.Tempo)).ToInt32());
        Assert.Equal(
            104,
            Marshal.OffsetOf<FfiAudioPlayOptions>(nameof(FfiAudioPlayOptions.TimeStretchQuality)).ToInt32()
        );
    }

    [Fact]
    public void InvalidTimeStretchSettingsFailBeforeTheNativeCall()
    {
        foreach (float tempo in new[] { 0, 0.24f, 4.01f, float.NaN, float.PositiveInfinity })
        {
            var options = new AudioPlayOptions { TimeStretch = new(tempo, 0, AudioTimeStretchQuality.Balanced) };
            AudioException refused = AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                FfiAudioPlayOptions.From(options)
            );
            Assert.Equal("invalid audio parameter tempo: must be finite and in 0.25..=4.0", refused.Message);
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            {
                var voice = default(AudioVoice);
                voice.Tempo = tempo;
            });
        }
        foreach (float transpose in new[] { -24.1f, 24.1f, float.NaN, float.NegativeInfinity })
        {
            var options = new AudioPlayOptions { TimeStretch = new(1, transpose, AudioTimeStretchQuality.Balanced) };
            AudioException refused = AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                FfiAudioPlayOptions.From(options)
            );
            Assert.Equal(
                "invalid audio parameter transposition: must be finite and in -24..=24 semitones",
                refused.Message
            );
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            {
                var voice = default(AudioVoice);
                voice.TransposeSemitones = transpose;
            });
        }
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            FfiAudioPlayOptions.From(new AudioPlayOptions { TimeStretch = new(1, 0, (AudioTimeStretchQuality)255) })
        );
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).TimeStretch);
        Assert.Throws<InvalidOperationException>(() => default(AudioVoice).TimeStretchLookaheadFrames);
    }
}

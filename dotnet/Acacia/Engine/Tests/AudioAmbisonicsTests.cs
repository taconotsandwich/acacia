using System.Numerics;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioAmbisonicsTests
{
    [Fact]
    public void BufferedAssetsCanCarryAndClearSoundfieldMetadata()
    {
        float[] samples = [1, 1, 0, 0, 0.5f, 0.5f, 0, 0];
        using var original = AudioClipAsset.Buffered(samples, 48_000, 4);
        using var tagged = original.Asset.WithAmbisonicFormat(AudioAmbisonicFormat.Ambix);
        using var cleared = tagged.Asset.WithAmbisonicFormat(null);
        Assert.Null(original.Asset.AmbisonicFormat);
        Assert.Equal(AudioAmbisonicFormat.Ambix, tagged.Asset.AmbisonicFormat);
        Assert.Null(cleared.Asset.AmbisonicFormat);
        Assert.True(tagged.Asset.SpeakerLayout.IsDiscrete);
        Assert.Equal(4, tagged.Asset.SpeakerLayout.Channels);
        Assert.Throws<InvalidOperationException>(() => tagged.Asset.WithSpeakerLayout(AudioSpeakerLayout.Quad));
        using var mono = AudioClipAsset.Buffered([0.5f], channels: 1);
        Assert.Throws<InvalidOperationException>(() => mono.Asset.WithAmbisonicFormat(AudioAmbisonicFormat.Fuma));
        Assert.Throws<ArgumentOutOfRangeException>(() => original.Asset.WithAmbisonicFormat((AudioAmbisonicFormat)2));
    }

    [Fact]
    public void BufferedAssetCreationRequiresCompleteFramesAndAValidFormat()
    {
        Assert.Throws<ArgumentException>(() => AudioClipAsset.Buffered([1,2,3], channels: 2));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioClipAsset.Buffered([1], sampleRate: 0, channels: 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioClipAsset.Buffered([], channels: 0));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioClipAsset.Buffered([], channels: 65));
        using var empty = AudioClipAsset.Buffered([], channels: 4);
        Assert.Null(empty.Asset.AmbisonicFormat);
    }

    [Fact]
    public void PlaybackScopePinsSoundfieldOptionsAndReleasesThem()
    {
        var options = new AudioAmbisonicOptions {
            Format = AudioAmbisonicFormat.Fuma, Space = AudioAmbisonicSpace.Listener,
            Rotation = Quaternion.CreateFromAxisAngle(Vector3.UnitY, 0.5f),
        };
        using var scope = new AudioPlayScope(new AudioPlayOptions { Ambisonic = options });
        GC.Collect();
        var native = System.Runtime.InteropServices.Marshal.PtrToStructure<FfiAudioAmbisonicOptions>(scope.Ambisonic);
        Assert.Equal(options, AudioAmbisonicOptions.From(native));
        Assert.Equal(20, System.Runtime.InteropServices.Marshal.SizeOf<FfiAudioAmbisonicOptions>());
        scope.Dispose();
        Assert.Equal(IntPtr.Zero, scope.Ambisonic);
        using var defaults = new AudioPlayScope(default);
        Assert.Equal(IntPtr.Zero, defaults.Ambisonic);
    }

    [Fact]
    public void InvalidPlaybackSoundfieldsFailBeforeNativeCalls()
    {
        foreach (var invalid in new[] {
            new AudioAmbisonicOptions { Format = (AudioAmbisonicFormat)2 },
            new AudioAmbisonicOptions { Space = (AudioAmbisonicSpace)2 },
            new AudioAmbisonicOptions { Rotation = new Quaternion() },
            new AudioAmbisonicOptions { Rotation = new Quaternion(float.NaN, 0, 0, 1) },
        })
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => new AudioPlayScope(new AudioPlayOptions { Ambisonic = invalid }));
            Assert.Throws<ArgumentOutOfRangeException>(() => Audio.PlayPcmStream(new AudioPcmStreamOptions { Channels = 4, Ambisonic = invalid }));
        }
        Assert.Throws<ArgumentException>(() => Audio.PlayPcmStream(new AudioPcmStreamOptions { Ambisonic = new AudioAmbisonicOptions() }));
        Assert.Throws<ArgumentException>(() => new AudioPlayScope(new AudioPlayOptions {
            Ambisonic = new AudioAmbisonicOptions(), MixMatrix = new AudioChannelMixMatrix(4, 2, new float[8]),
        }));
        var voice = new AudioVoice(42);
        Assert.Throws<ArgumentOutOfRangeException>(() => voice.AmbisonicRotation = new Quaternion());
        Assert.Throws<InvalidOperationException>(() => voice.Ambisonic);
        Assert.Throws<InvalidOperationException>(() => voice.AmbisonicRotation = Quaternion.Identity);
    }

    [Theory]
    [InlineData(AudioAmbisonicFormat.Ambix)]
    [InlineData(AudioAmbisonicFormat.Fuma)]
    public void EncodingRotationAndDecodingKeepWorldDirection(AudioAmbisonicFormat format)
    {
        float[] front = new float[4], left = new float[4], stereo = new float[2];
        AudioAmbisonics.EncodingMatrix(format, Vector3.UnitX).Process([1], front);
        AudioAmbisonics.RotationMatrix(format, Quaternion.CreateFromAxisAngle(Vector3.UnitZ, MathF.PI / 2)).Process(front, left);
        AudioAmbisonics.DecodingMatrix(format, AudioSpeakerLayout.Stereo).Process(left, stereo);
        Assert.Equal(1f, stereo[0], 5);
        Assert.Equal(0f, stereo[1], 5);
        AudioAmbisonics.DecodingMatrix(format, new AudioSpeakerLayout([AudioSpeaker.FrontRight, AudioSpeaker.FrontLeft])).Process(left, stereo);
        Assert.Equal(0f, stereo[0], 5);
        Assert.Equal(1f, stereo[1], 5);
    }

    [Fact]
    public void FormatConversionAppliesFumaNormalizationAndChannelOrder()
    {
        float[] ambix = new float[4], recovered = new float[4];
        AudioAmbisonics.ConversionMatrix(AudioAmbisonicFormat.Fuma, AudioAmbisonicFormat.Ambix).Process([2, 3, 5, 7], ambix);
        Assert.Equal(new float[] { 2 * MathF.Sqrt(2), 5, 7, 3 }, ambix);
        AudioAmbisonics.ConversionMatrix(AudioAmbisonicFormat.Ambix, AudioAmbisonicFormat.Fuma).Process(ambix, recovered);
        for (int index = 0; index < 4; index++) Assert.Equal(new float[] { 2, 3, 5, 7 }[index], recovered[index], 5);
    }

    [Fact]
    public void InvalidSoundfieldsFailBeforePcmProcessing()
    {
        Assert.Throws<InvalidOperationException>(() => AudioAmbisonics.EncodingMatrix(AudioAmbisonicFormat.Ambix, Vector3.Zero));
        Assert.Throws<InvalidOperationException>(() => AudioAmbisonics.RotationMatrix(AudioAmbisonicFormat.Ambix, new Quaternion()));
        Assert.Throws<InvalidOperationException>(() => AudioAmbisonics.ConversionMatrix((AudioAmbisonicFormat)9, AudioAmbisonicFormat.Ambix));
        Assert.Throws<InvalidOperationException>(() => AudioAmbisonics.DecodingMatrix(AudioAmbisonicFormat.Ambix, AudioSpeakerLayout.Discrete(4)));
    }

    [Fact]
    public void SoundfieldPlaybackAndRotationValidateArgumentsAndSurfaceNativeErrors()
    {
        var clip = new AudioClipAsset(AssetId.New(), 1);
        Assert.Throws<ArgumentNullException>(() => Audio.PlaySoundfield(null!, 1));
        Assert.Throws<InvalidOperationException>(() => Audio.PlaySoundfield(new AudioClipAsset(AssetId.Empty, 1), 1));
        Assert.Throws<InvalidOperationException>(() => Audio.PlaySoundfield(new AudioClipAsset(AssetId.New(), 0), 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.PlaySoundfield(clip, 0));
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.PlaySoundfield(clip, 6));
        Assert.Throws<ArgumentException>(() => Audio.PlaySoundfield(
            clip, 1, new AudioPlayOptions { MixMatrix = new AudioChannelMixMatrix(4, 2, new float[8]) }));
        Assert.Throws<ArgumentException>(() => Audio.PlaySoundfield(
            clip, 1, new AudioPlayOptions { Ambisonic = new AudioAmbisonicOptions() }));
        Assert.Throws<ArgumentException>(() => Audio.PlaySoundfield(
            clip, 1, new AudioPlayOptions { Spatializer = new AudioSpatializer("custom") }));
        Assert.Throws<InvalidOperationException>(() => Audio.PlaySoundfield(clip, 1));

        var voice = new AudioVoice(42);
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.RotateSoundfield(voice, 0, Quaternion.Identity));
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.RotateSoundfield(voice, 6, Quaternion.Identity));
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.RotateSoundfield(voice, 1, new Quaternion()));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => Audio.RotateSoundfield(voice, 1, new Quaternion(float.NaN, 0, 0, 1)));
        Assert.Throws<InvalidOperationException>(() => Audio.RotateSoundfield(default, 1, Quaternion.Identity));
        Assert.Throws<InvalidOperationException>(() => Audio.RotateSoundfield(voice, 1, Quaternion.Identity));
    }
}

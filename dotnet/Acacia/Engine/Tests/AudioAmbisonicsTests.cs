using System.Numerics;
using Acacia.Engine.Audio;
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
        Assert.Throws<ArgumentException>(() => AudioClipAsset.Buffered([1, 2, 3], channels: 2));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioClipAsset.Buffered([1], sampleRate: 0, channels: 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioClipAsset.Buffered([], channels: 0));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioClipAsset.Buffered([], channels: 65));
        using var empty = AudioClipAsset.Buffered([], channels: 4);
        Assert.Null(empty.Asset.AmbisonicFormat);
    }

    [Fact]
    public void PlaybackScopePinsSoundfieldOptionsAndReleasesThem()
    {
        var options = new AudioAmbisonicOptions
        {
            Format = AudioAmbisonicFormat.Fuma,
            Space = AudioAmbisonicSpace.Listener,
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
        foreach (
            var invalid in new[]
            {
                new AudioAmbisonicOptions { Format = (AudioAmbisonicFormat)2 },
                new AudioAmbisonicOptions { Space = (AudioAmbisonicSpace)2 },
                new AudioAmbisonicOptions { Rotation = new Quaternion() },
                new AudioAmbisonicOptions { Rotation = new Quaternion(float.NaN, 0, 0, 1) },
            }
        )
        {
            Assert.Throws<ArgumentOutOfRangeException>(() =>
                new AudioPlayScope(new AudioPlayOptions { Ambisonic = invalid })
            );
            Assert.Throws<ArgumentOutOfRangeException>(() =>
                Audio.Audio.PlayPcmStream(new AudioPcmStreamOptions { Channels = 4, Ambisonic = invalid })
            );
        }
        Assert.Throws<ArgumentException>(() =>
            Audio.Audio.PlayPcmStream(new AudioPcmStreamOptions { Ambisonic = new AudioAmbisonicOptions() })
        );
        Assert.Throws<ArgumentException>(() =>
            new AudioPlayScope(
                new AudioPlayOptions
                {
                    Ambisonic = new AudioAmbisonicOptions(),
                    MixMatrix = new AudioChannelMixMatrix(4, 2, new float[8]),
                }
            )
        );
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
        float[] front = new float[4],
            left = new float[4],
            stereo = new float[2];
        AudioAmbisonics.EncodingMatrix(format, Vector3.UnitX).Process([1], front);
        AudioAmbisonics
            .RotationMatrix(format, Quaternion.CreateFromAxisAngle(Vector3.UnitZ, MathF.PI / 2))
            .Process(front, left);
        AudioAmbisonics.DecodingMatrix(format, AudioSpeakerLayout.Stereo).Process(left, stereo);
        Assert.Equal(1f, stereo[0], 5);
        Assert.Equal(0f, stereo[1], 5);
        AudioAmbisonics
            .DecodingMatrix(format, new AudioSpeakerLayout([AudioSpeaker.FrontRight, AudioSpeaker.FrontLeft]))
            .Process(left, stereo);
        Assert.Equal(0f, stereo[0], 5);
        Assert.Equal(1f, stereo[1], 5);
    }

    [Fact]
    public void FormatConversionAppliesFumaNormalizationAndChannelOrder()
    {
        float[] ambix = new float[4],
            recovered = new float[4];
        AudioAmbisonics
            .ConversionMatrix(AudioAmbisonicFormat.Fuma, AudioAmbisonicFormat.Ambix)
            .Process([2, 3, 5, 7], ambix);
        Assert.Equal(new float[] { 2 * MathF.Sqrt(2), 5, 7, 3 }, ambix);
        AudioAmbisonics
            .ConversionMatrix(AudioAmbisonicFormat.Ambix, AudioAmbisonicFormat.Fuma)
            .Process(ambix, recovered);
        for (int index = 0; index < 4; index++)
            Assert.Equal(new float[] { 2, 3, 5, 7 }[index], recovered[index], 5);
    }

    [Fact]
    public void InvalidSoundfieldsFailBeforePcmProcessing()
    {
        Assert.Throws<InvalidOperationException>(() =>
            AudioAmbisonics.EncodingMatrix(AudioAmbisonicFormat.Ambix, Vector3.Zero)
        );
        Assert.Throws<InvalidOperationException>(() =>
            AudioAmbisonics.RotationMatrix(AudioAmbisonicFormat.Ambix, new Quaternion())
        );
        Assert.Throws<InvalidOperationException>(() =>
            AudioAmbisonics.ConversionMatrix((AudioAmbisonicFormat)9, AudioAmbisonicFormat.Ambix)
        );
        Assert.Throws<InvalidOperationException>(() =>
            AudioAmbisonics.DecodingMatrix(AudioAmbisonicFormat.Ambix, AudioSpeakerLayout.Discrete(4))
        );
    }

    [Fact]
    public void AmbisonicOrderValidatesRangeAndComputesChannelCounts()
    {
        var defaultOrder = new AmbisonicOrder();
        Assert.Equal((byte)1, defaultOrder.Value);
        Assert.Equal((ushort)4, defaultOrder.ChannelCount);
        defaultOrder.Validate();

        Assert.Equal((ushort)9, new AmbisonicOrder(2).ChannelCount);
        Assert.Equal((ushort)16, new AmbisonicOrder(3).ChannelCount);
        Assert.Equal((ushort)25, new AmbisonicOrder(4).ChannelCount);
        Assert.Equal((ushort)36, new AmbisonicOrder(5).ChannelCount);

        Assert.Throws<ArgumentOutOfRangeException>(() => new AmbisonicOrder(0));
        Assert.Throws<ArgumentOutOfRangeException>(() => new AmbisonicOrder(6));
        Assert.Throws<ArgumentOutOfRangeException>(() => default(AmbisonicOrder).Validate());
        Assert.Throws<ArgumentOutOfRangeException>(() => _ = default(AmbisonicOrder).ChannelCount);
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioSoundfield.EncodingMatrix(default, Vector3.UnitX));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioSoundfield.DecodingMatrix(default, AudioSpeakerLayout.Stereo)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => default(AmbisonicOrder).EncodingMatrix(Vector3.UnitX));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            default(AmbisonicOrder).DecodingMatrix(AudioSpeakerLayout.Stereo)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            default(AmbisonicOrder).RotatedDecodingMatrix(AudioSpeakerLayout.Stereo, Quaternion.Identity)
        );
    }

    [Fact]
    public void SoundfieldPlaybackAndRotationValidateArgumentsAndSurfaceNativeErrors()
    {
        var clip = new AudioClipAsset(AssetId.New(), 1);
        var first = new AmbisonicOrder(1);
        Assert.Throws<ArgumentNullException>(() => Audio.Audio.PlaySoundfield(null!, first));
        Assert.Throws<InvalidOperationException>(() =>
            Audio.Audio.PlaySoundfield(new AudioClipAsset(AssetId.Empty, 1), first)
        );
        Assert.Throws<ArgumentException>(() => new AudioClipAsset(AssetId.New(), 0));
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.Audio.PlaySoundfield(clip, default));
        Assert.Throws<ArgumentException>(() =>
            Audio.Audio.PlaySoundfield(
                clip,
                first,
                new AudioPlayOptions { MixMatrix = new AudioChannelMixMatrix(4, 2, new float[8]) }
            )
        );
        Assert.Throws<ArgumentException>(() =>
            Audio.Audio.PlaySoundfield(clip, first, new AudioPlayOptions { Ambisonic = new AudioAmbisonicOptions() })
        );
        Assert.Throws<ArgumentException>(() =>
            Audio.Audio.PlaySoundfield(
                clip,
                first,
                new AudioPlayOptions { Spatializer = new AudioSpatializer("custom") }
            )
        );
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.PlaySoundfield(clip, first));

        var voice = new AudioVoice(42);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Audio.Audio.RotateSoundfield(voice, default, Quaternion.Identity)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => Audio.Audio.RotateSoundfield(voice, first, new Quaternion()));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Audio.Audio.RotateSoundfield(voice, first, new Quaternion(float.NaN, 0, 0, 1))
        );
        Assert.Throws<InvalidOperationException>(() =>
            Audio.Audio.RotateSoundfield(default, first, Quaternion.Identity)
        );
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.RotateSoundfield(voice, first, Quaternion.Identity));
    }
}

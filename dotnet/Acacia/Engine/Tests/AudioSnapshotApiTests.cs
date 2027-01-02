using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioSnapshotApiTests
{
    [Fact]
    public void SnapshotControlsValidateArgumentsAndReportUnavailableRuntime()
    {
        Assert.Equal(
            "invalid audio event: unknown snapshot ''",
            AudioExceptionTests.Refused<AudioError.InvalidEvent>(() => AudioMixer.ActivateSnapshot("")).Message
        );
        Assert.Equal(
            "invalid audio event: unknown active snapshot ''",
            AudioExceptionTests
                .Refused<AudioError.InvalidEvent>(() => AudioMixer.DeactivateSnapshot("", AudioFade.Immediate))
                .Message
        );
        Assert.Throws<ArgumentException>(() => AudioMixer.ActivateSnapshot(" ", AudioFade.Immediate));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioMixer.ActivateSnapshot("room", AudioFade.Linear(float.NaN))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioMixer.DeactivateSnapshot("room", AudioFade.Linear(-1)));
        foreach (float seconds in new[] { float.NaN, -1f })
        {
            var fade = new AudioFade { Seconds = seconds };
            Assert.Equal(
                "invalid audio parameter seconds: must be finite and non-negative",
                AudioExceptionTests
                    .Refused<AudioError.InvalidParameter>(() => AudioMixer.ActivateSnapshot("", fade))
                    .Message
            );
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => AudioMixer.DeactivateSnapshot("room", fade));
            Assert.Equal(
                "invalid audio parameter fade: must be finite and non-negative",
                AudioExceptionTests
                    .Refused<AudioError.InvalidParameter>(() => AudioMixer.MasterBus.FadeVolumeTo(1, fade))
                    .Message
            );
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
                new AudioVca(new AudioVcaId(1)).FadeVolumeTo(1, fade)
            );
        }
        Assert.Throws<ArgumentException>(() => AudioMixer.IsSnapshotActive(" "));
        Assert.Throws<ArgumentNullException>(() => AudioMixer.RegisterSnapshot(null!));
        Assert.Throws<ArgumentException>(() => AudioMixer.RegisterSnapshot(new AudioSnapshotAsset(AssetId.Empty, 1)));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.IsSnapshotActive("room"));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.ActivateSnapshot("room", AudioFade.Immediate));
        Assert.Throws<InvalidOperationException>(() => AudioMixer.DeactivateSnapshot("room", AudioFade.Immediate));
    }

    [Fact]
    public void UnloadedSnapshotMetadataDoesNotBecomeAUsableNameOrFade()
    {
        var snapshot = new AudioSnapshotAsset(AssetId.New(), ulong.MaxValue);
        Assert.Throws<InvalidOperationException>(() => snapshot.Name);
        Assert.Throws<InvalidOperationException>(() => snapshot.FadeInSeconds);
        Assert.Throws<InvalidOperationException>(() => snapshot.FadeOutSeconds);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AudioMixer.ActivateSnapshot(snapshot, AudioFade.Linear(float.NaN))
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            AudioMixer.ActivateSnapshot(snapshot, new AudioFade { Seconds = float.NaN })
        );
    }
}

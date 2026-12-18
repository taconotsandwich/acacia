using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioSnapshotApiTests
{
    [Fact]
    public void SnapshotControlsValidateArgumentsAndReportUnavailableRuntime()
    {
        Assert.Throws<ArgumentException>(() => AudioMixer.ActivateSnapshot("", 0));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioMixer.ActivateSnapshot("room", float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioMixer.DeactivateSnapshot("room", -1));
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
    }
}

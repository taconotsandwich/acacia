using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioRoomSettingsTests
{
    [Fact]
    public void DiffractionDefaultsMatchTheEngine()
    {
        var settings = new AudioDiffractionSettings();
        Assert.Equal(4, settings.MaxPortals);
        Assert.Equal([(0f, 0f), (180f, 1f)], settings.Points);
        Assert.Equal(CurveShape.Linear, settings.Shape);
        Assert.Equal(4, (int)CurveShape.Constant);
    }

    [Fact]
    public void SettingsRequireAValueAndAnAudioWorld()
    {
        Assert.Throws<ArgumentNullException>(() => Audio.Audio.ReflectionSettings = null!);
        Assert.Throws<ArgumentNullException>(() => Audio.Audio.DiffractionSettings = null!);
        Assert.Throws<ArgumentNullException>(() =>
            Audio.Audio.DiffractionSettings = new AudioDiffractionSettings { Points = null! }
        );
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.ReflectionSettings);
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.ReflectionSettings = new AudioReflectSettings());
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.DiffractionSettings);
        Assert.Throws<InvalidOperationException>(() =>
            Audio.Audio.DiffractionSettings = new AudioDiffractionSettings()
        );
        Assert.Throws<InvalidOperationException>(() => Audio.Audio.Language);
    }

    [Fact]
    public void ReverbLevelAndEventSendsRequireALiveOwner()
    {
        var voice = default(AudioVoice);
        Assert.Throws<InvalidOperationException>(() => voice.ReverbLevel);
        Assert.Throws<InvalidOperationException>(() => voice.ReverbLevel = 1f);
        var instance = new AudioEventInstance(42);
        Assert.Throws<ArgumentNullException>(() => instance.GetSendLevel(null!));
        Assert.Throws<InvalidOperationException>(() => instance.GetSendLevel(AudioMixer.MusicBus));
        Assert.Throws<InvalidOperationException>(() => instance.Bus);
    }
}

using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class AudioTapeTests
{
    [Fact]
    public void TapeControlsValidateThenRequireAnAudioWorld()
    {
        var voice = new AudioVoice(42);
        foreach (float speed in new[] { -1f, 1.01f, float.NaN, float.PositiveInfinity })
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () => voice.SetTapeSpeed(speed));
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            voice.SetTapeSpeed(0, new AudioFade { Seconds = -1 })
        );
        Assert.Throws<InvalidOperationException>(() => voice.SetTapeSpeed(0, AudioFade.Linear(1)));
        Assert.Throws<InvalidOperationException>(() => voice.TapeSpeed);
    }
}

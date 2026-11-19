using Acacia.Engine;
using Acacia.Testing;

public sealed class ManagedMusicTrigger
{
    private const int LoadFrames = 60;

    [AcaciaTest(Fixture = "assets/worlds/audio.acacia", MaxFrames = 160,
        Tags = new[] { "audio", "abi" })]
    public async Task PostedTriggerReportsItsStatus(TestContext test)
    {
        using var definition = Assets.Load(Assets.Resolve<AudioEventAsset>("project://assets/audio/music_trigger_event.acaciadata"));
        AudioEventAsset asset = await definition.Ready;
        using var music = Audio.CreateEvent(asset);
        Expect.Equal(default, Audio.GetMusicTriggerStatus(music, "hit"));
        bool refused = false;
        try { Audio.PostMusicTrigger(music, "hit"); }
        catch (InvalidOperationException) { refused = true; }
        Expect.True(refused);

        music.Start();
        Audio.PostMusicTrigger(music, "hit");
        AudioMusicTriggerStatus posted = Audio.GetMusicTriggerStatus(music, "hit");
        Expect.True(posted.Pending);
        Expect.True(posted.LastStartSample is null);
        Expect.True(posted.Error is null);

        // The mixer only moves when this test renders, so the music is still
        // playing while the stinger's event loads.
        AudioMusicTriggerStatus started = await Settled(test, music, "hit");
        Expect.True(started.LastStartSample is not null);
        Expect.True(started.Error is null);

        Audio.PostMusicTrigger(music, "broken");
        AudioMusicTriggerStatus failed = await Settled(test, music, "broken");
        Expect.True(failed.LastStartSample is null);
        Expect.True(failed.Error is { Length: > 0 });
        Expect.Equal(started, Audio.GetMusicTriggerStatus(music, "hit"));
        test.Observe("music_trigger", new Dictionary<string, object?> {
            ["pending_read"] = true, ["start_sample_read"] = true, ["error_read"] = true,
        });
        music.Stop();
    }

    private static async Task<AudioMusicTriggerStatus> Settled(
        TestContext test, AudioEventInstance music, string trigger)
    {
        AudioMusicTriggerStatus status = Audio.GetMusicTriggerStatus(music, trigger);
        for (int frame = 0; status.Pending && frame < LoadFrames; frame++) {
            await test.Wait.Frames(1);
            status = Audio.GetMusicTriggerStatus(music, trigger);
        }
        Expect.False(status.Pending);
        return status;
    }
}

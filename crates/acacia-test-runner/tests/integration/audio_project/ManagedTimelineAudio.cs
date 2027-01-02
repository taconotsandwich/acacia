using Acacia.Engine.Animation;
using Acacia.Engine;
using Acacia.Engine.Audio;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;
using Acacia.Testing;

/// <summary>
/// Plays the registered AudioTrackBinder through the engine's own TimelinePlayer on a real node,
/// which the engine ticks, and reads the result from the manual mixer. Each scenario plays a
/// timeline asset authored in the fixture project, as a game plays the timelines its editor wrote.
/// The ramp sound encodes its playback position in its sample value, so a block of rendered
/// audio says where each voice is reading and how many voices are sounding. The mixer only moves
/// when this test renders, so the head and the position differ on purpose: a voice restarted at
/// the head reads somewhere else.
/// </summary>
public sealed class ManagedTimelineAudio
{
    private const int SampleRate = 48_000;
    private const int Block = 256;

    // Written by managed.rs: ramp(p) = RampBase + RampSlope * p seconds, level is constant.
    private const double RampBase = 0.05;
    private const double RampSlope = 0.1;
    private const double Level = 0.1;

    // One millisecond of playback position on the ramp, far under the 16.7 ms a frame moves the head.
    private const double Tolerance = RampSlope * 0.001;

    private static readonly TimelineBindingId Target = new("Target");

    [AcaciaTest(Fixture = "assets/worlds/timeline_audio.acacia", MaxFrames = 240,
        Tags = new[] { "audio", "managed", "timeline" })]
    public async Task RenderedThroughTheRealBinder(TestContext test)
    {
        using var rampHandle = Assets.Load(Assets.Resolve<AudioClipAsset>("project://assets/audio/timeline_ramp.wav"));
        using var levelHandle = Assets.Load(Assets.Resolve<AudioClipAsset>("project://assets/audio/timeline_level.wav"));
        using var seekHandle = Assets.Load(Authored("timeline_seek"));
        using var oneClipHandle = Assets.Load(Authored("timeline_one_clip"));
        using var loopHandle = Assets.Load(Authored("timeline_loop"));
        using var overlapHandle = Assets.Load(Authored("timeline_overlap"));
        using var clipEndsHandle = Assets.Load(Authored("timeline_clip_ends"));
        await rampHandle.Ready;
        AudioClipAsset level = await levelHandle.Ready;
        var timelines = new Timelines(
            await seekHandle.Ready,
            await oneClipHandle.Ready,
            await loopHandle.Ready,
            await overlapHandle.Ready,
            await clipEndsHandle.Ready);
        // A wait resumes before that frame's Update, so the first tick has run only after two.
        await test.Wait.Frames(2);
        Expect.Equal<AudioOutputMode?>(AudioOutputMode.Manual, Audio.OutputMode);
        Expect.IsTrue(Time.DeltaTime > 0f, "the engine ticks the player");
        // The fixture's node carries the engine's own player, not a game subclass of it.
        TimelinePlayer player = World.FindByName("Timeline player")?.Get<TimelinePlayer>()
            ?? throw new InvalidOperationException("The fixture's node has no engine TimelinePlayer.");

        AudioSource3D source = Audio.Spawn3D(level, new AudioSpawnOptions { AutoPlay = false });
        ExpectSilent("before the first voice");
        double gain = Calibrate(source);
        var scene = new Scene(test, player, source, timelines, gain);

        await scene.SeekIntoAClip();
        double resumedAfter = await scene.PauseAndResume();
        await scene.CrossALoop();
        await scene.OverlapThenMuteOneTrack();
        await scene.OneClipEndsWhileTheOtherPlays();
        await scene.StopLeavesAnUnrelatedVoice(level);
        await scene.DestroyedSourceTakesItsVoice(level);
        await scene.DestroyedPlayerStopsItsVoice();

        source.Node.Destroy();
        await test.Wait.Frames(2);
        ExpectSilent("after everything was destroyed");
        AudioDiagnostics diagnostics = Audio.Diagnostics;
        Expect.Equal(0UL, diagnostics.VoicesRejected);
        Expect.Equal(0UL, diagnostics.CommandsDropped);
        test.Observe("timeline_audio", new Dictionary<string, object?> {
            ["gain"] = gain,
            ["resume_read_seconds_past_the_pause"] = resumedAfter,
        });
    }

    private static AssetRef<TimelineAsset> Authored(string name) =>
        Assets.Resolve<TimelineAsset>($"project://assets/timelines/{name}.acaciadata");

    // The source's own gain, measured without the binder: the 3D path decides it, not the signal.
    private static double Calibrate(AudioSource3D source)
    {
        AudioVoice direct = Looped(source);
        Audio.Render(Block);
        float[] held = RenderMono(Block);
        double gain = held[Block - 1] / Level;
        Expect.IsTrue(gain > 0.1 && gain < 2.0, $"source gain {gain}");
        foreach (float sample in held)
            Expect.Near(gain * Level, sample, Tolerance * gain, "a looped constant renders constant");
        direct.Stop();
        Audio.Render(Block);
        ExpectSilent("after the calibration voice stopped");
        return gain;
    }

    // A voice that loops with the source's settings. The timeline plays with them too, and does not loop.
    private static AudioVoice Looped(AudioSource3D source)
    {
        source.Looping = true;
        AudioVoice voice = source.Play();
        source.Looping = false;
        return voice;
    }

    private static float[] RenderMono(int frames)
    {
        float[] stereo = Audio.Render(frames);
        var mono = new float[frames];
        for (int frame = 0; frame < frames; frame++)
            mono[frame] = (stereo[frame * 2] + stereo[frame * 2 + 1]) * 0.5f;
        return mono;
    }

    private static void ExpectSilent(string when)
    {
        foreach (float sample in Audio.Render(Block))
            Expect.Equal(0f, sample, $"silence {when}");
    }

    // The authored timelines: one ramp clip from 1 s to 4 s, one from 0 s to 4 s, one looping over its
    // 2 s, the ramp beside a level clip over the same 4 s, and the ramp beside a level clip of 2 s.
    private sealed record Timelines(
        TimelineAsset Seek,
        TimelineAsset OneClip,
        TimelineAsset Loop,
        TimelineAsset Overlap,
        TimelineAsset ClipEnds);

    private sealed class Scene(
        TestContext test,
        TimelinePlayer player,
        AudioSource3D source,
        Timelines timelines,
        double gain)
    {
        public async Task SeekIntoAClip()
        {
            Use(timelines.Seek, LoopMode.Once, source);
            player.Play();
            double position = ExpectRamp(await SeekAndTick(2.5f) - 1f, "seek into the clip");

            // Ticks that only advance must not restart it: each moves the head 800 frames while
            // 512 are rendered, so a voice restarted at the head would read ahead.
            await test.Wait.Frames(1);
            position = ExpectRamp(position, "a tick without a jump");
            await test.Wait.Frames(1);
            ExpectRamp(position, "another tick without a jump");

            // A seek back mid-play replaces the voice: one ramp at the new place, not two summed.
            ExpectRamp(await SeekAndTick(1.25f) - 1f, "seek back mid-play");

            await Stop("seek");
        }

        public async Task<double> PauseAndResume()
        {
            Use(timelines.OneClip, LoopMode.Once, source);
            player.Play();
            double position = ExpectRamp(await SeekAndTick(2f), "before the pause");

            player.Pause();
            await test.Wait.Frames(2);
            Audio.Render(Block);
            ExpectSilent("while paused");
            ExpectSilent("still paused, later");

            // The head runs on for four ticks, so a voice restarted at the head would read 67 ms ahead.
            player.Play();
            await test.Wait.Frames(4);
            Audio.Render(Block);
            float[] held = RenderMono(Block);
            double read = (held[Block - 1] / gain - RampBase) / RampSlope;
            double advanced = read - position;
            // The voice read 2 * Block - 1 frames since it resumed, plus whatever it read in the block
            // that rendered while the pause took hold.
            double least = (2 * Block - 1) / (double)SampleRate;
            double most = (3 * Block - 1) / (double)SampleRate;
            Expect.IsTrue(advanced >= least - 0.001 && advanced <= most + 0.001,
                $"resume read {read}s, {advanced}s past the pause at {position}s");

            await Stop("pause");
            return advanced;
        }

        public async Task CrossALoop()
        {
            Use(timelines.Loop, LoopMode.Loop, source);
            player.Play();
            float before = await SeekAndTick(1.97f);
            ExpectRamp(before, "the last tick before the wrap");
            Expect.IsTrue(before < 2f && before + Time.DeltaTime > 2f,
                $"head {before} one tick short of the wrap");

            await test.Wait.Frames(1);
            float after = player.CurrentTime;
            Expect.IsTrue(after < before && after < Time.DeltaTime, $"head {after} wrapped");
            double position = ExpectRamp(after, "the wrap restarts the one voice at the new head");

            await test.Wait.Frames(1);
            ExpectRamp(position, "a tick after the wrap");

            await Stop("loop");
        }

        public async Task OverlapThenMuteOneTrack()
        {
            Use(timelines.Overlap, LoopMode.Once, source);
            player.Play();
            double position = ExpectRamp(await SeekAndTick(1f), "two tracks overlapping", Level);

            // Muting a track is an editor toggle with no game API, so the test reaches the timeline
            // the asset loaded, as the editor does.
            timelines.Overlap.Timeline!.Tracks.Single(track => track.Name == "level").Muted = true;
            await test.Wait.Frames(2);
            position = ExpectRamp(position, "the ramp alone after the other track muted");
            await test.Wait.Frames(1);
            ExpectRamp(position, "the ramp still running");

            await Stop("overlap");
        }

        public async Task OneClipEndsWhileTheOtherPlays()
        {
            Use(timelines.ClipEnds, LoopMode.Once, source);
            player.Play();
            double position = ExpectRamp(await SeekAndTick(1.97f), "both clips inside", Level);

            await test.Wait.Frames(2);
            Expect.IsTrue(player.CurrentTime > 2f, $"head {player.CurrentTime} left the shorter clip");
            ExpectRamp(position, "the ramp alone after the other clip ended");

            await Stop("clip exit");
        }

        public async Task StopLeavesAnUnrelatedVoice(AudioClipAsset sound)
        {
            source.SetSound(sound);
            AudioVoice unrelated = Looped(source);
            Use(timelines.OneClip, LoopMode.Once, source);
            player.Play();
            ExpectRamp(await SeekAndTick(1f), "a timeline voice beside an unrelated one", Level);

            player.Stop();
            await test.Wait.Frames(2);
            Audio.Render(Block);
            foreach (float sample in RenderMono(Block))
                Expect.Near(gain * Level, sample, Tolerance * gain, "the unrelated voice survives the stop");

            unrelated.Stop();
            Audio.Render(Block);
            ExpectSilent("after the unrelated voice stopped");
        }

        public async Task DestroyedSourceTakesItsVoice(AudioClipAsset sound)
        {
            AudioSource3D doomed = Audio.Spawn3D(sound, new AudioSpawnOptions { AutoPlay = false });
            Use(timelines.OneClip, LoopMode.Once, doomed);
            player.Play();
            ExpectRamp(await SeekAndTick(1f), "a voice on a source about to go");

            // The head stays inside the clip, so only the source's going can silence this.
            doomed.Node.Destroy();
            await test.Wait.Frames(3);
            Audio.Render(Block);
            ExpectSilent("after the source was destroyed");

            await Stop("destroyed source");
        }

        public async Task DestroyedPlayerStopsItsVoice()
        {
            Use(timelines.OneClip, LoopMode.Once, source);
            player.Play();
            ExpectRamp(await SeekAndTick(1f), "a voice on a player about to go");

            Node playerNode = player.Node;
            playerNode.Destroy();
            await test.Wait.Frames(3);
            Expect.IsFalse(playerNode.IsAlive, "the player's node was destroyed");
            Audio.Render(Block);
            ExpectSilent("after the player's node was destroyed");
        }

        private async Task<float> SeekAndTick(float time)
        {
            player.Seek(time);
            await test.Wait.Frames(1);
            Expect.Near(time + Time.DeltaTime, player.CurrentTime, 1e-4, "one engine tick since the seek");
            return player.CurrentTime;
        }

        // Renders two blocks and checks the second frame by frame, which leaves the first for any
        // declick. Returns the position the ramp has reached.
        private double ExpectRamp(double start, string what, double beside = 0.0)
        {
            Audio.Render(Block);
            float[] held = RenderMono(Block);
            for (int frame = 0; frame < Block; frame++)
            {
                double position = start + (Block + frame) / (double)SampleRate;
                double expected = gain * (RampBase + RampSlope * position + beside);
                Expect.Near(expected, held[frame], Tolerance * gain, $"{what}, frame {frame}");
            }
            return start + 2 * Block / (double)SampleRate;
        }

        // The binder's watcher reads the stop on a later frame, then any declick renders away.
        private async Task Stop(string what)
        {
            player.Stop();
            await test.Wait.Frames(2);
            Audio.Render(Block);
            ExpectSilent($"after the {what} player stopped");
            await test.Wait.Frames(2);
            ExpectSilent($"after more frames on the stopped {what} player");
        }

        private void Use(TimelineAsset timeline, LoopMode wrap, AudioSource3D target)
        {
            player.LoopMode = wrap;
            player.SetTimeline(timeline, new TimelineBindingSet().BindEntity(Target, target.Entity));
            foreach (TimelineValidationDiagnostic diagnostic in player.Validate())
                Expect.IsTrue(diagnostic.Severity != TimelineDiagnosticSeverity.Error, diagnostic.Message);
            // The player keeps its binders to itself; this asks the registry it builds them from.
            foreach (TimelineTrack track in timeline.Timeline!.Tracks)
            {
                Expect.IsTrue(TimelineRegistry.TryCreate(track.TypeId, out ITrackBinder? binder) && binder is AudioTrackBinder,
                    "the registry supplies the real binder");
            }
        }
    }
}

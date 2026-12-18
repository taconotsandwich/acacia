using Acacia.Engine.Audio;
using Acacia.Engine.Curves;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenAudioTargetTests
{
    private static readonly TweenSettings Manual = new() { Clock = TweenClock.Manual };

    private static TweenClip Volume(AudioVoice voice, float to) =>
        TweenClip.To(TweenTargets.AudioVolume(voice), to, 1, Manual);

    [Fact]
    public void OvershootingEaseKeepsValidAudioTweensAlive()
    {
        WithVoice(voice =>
        {
            var settings = Manual with { Ease = Ease.Back(EaseDirection.Out, 2) };
            int completions = 0;
            var volume = Volume(voice, 0).With(settings).Play().OnComplete(() => completions++);
            var pitch = TweenClip
                .To(TweenTargets.AudioPitch(voice), 0.01f, 1, settings)
                .Play()
                .OnComplete(() => completions++);
            TweenPlugin.Advance(0.5);
            Assert.True(volume.IsActive && pitch.IsActive);
            Assert.Equal(0f, voice.Volume);
            Assert.Equal(1f / 16f, voice.PlaybackRate);
            TweenPlugin.Advance(0.5);
            Assert.False(volume.IsActive || pitch.IsActive);
            Assert.Equal(2, completions);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void SequenceCapturesTheVolumeAtActivationAndKeepsPitchIndependent(bool small)
    {
        WithVoice(voice =>
        {
            int completions = 0;
            var sequence = Volume(voice, 0)
                .Append(Volume(voice, 1))
                .With(Manual)
                .Play()
                .OnComplete(() => completions++);
            var pitch = TweenClip.To(TweenTargets.AudioPitch(voice), 2f, 1, Manual with { Delay = 1 }).Play();
            if (small)
                for (int i = 0; i < 3; i++)
                    TweenPlugin.Advance(0.5);
            else
                TweenPlugin.Advance(1.5);
            Assert.Equal(0.5f, voice.Volume);
            Assert.Equal(1.5f, voice.PlaybackRate);
            Assert.True(sequence.IsActive && pitch.IsActive);
            TweenPlugin.Advance(0.5);
            Assert.Equal(1f, voice.Volume);
            Assert.Equal(2f, voice.PlaybackRate);
            Assert.Equal(1, completions);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Theory]
    [InlineData(0, false)]
    [InlineData(1, false)]
    [InlineData(2, false)]
    [InlineData(0, true)]
    [InlineData(1, true)]
    [InlineData(2, true)]
    public void StoppedVoicesReleaseCallbacksForActivePausedDelayedAndForcedPlayback(int state, bool complete)
    {
        WithVoice(voice =>
        {
            var handle = Volume(voice, 0).With(Manual with { Delay = state == 2 ? 100 : 0 }).Play();
            int completions = 0,
                terminations = 0;
            handle
                .OnComplete(() => completions++)
                .OnTerminated(result =>
                {
                    Assert.Equal(TweenOutcome.TargetDestroyed, result.Outcome);
                    terminations++;
                });
            if (state == 1)
                handle.Pause();
            voice.Stop();
            if (complete)
            {
                handle.Complete();
                TweenPlugin.DrainCallbacks();
            }
            else
                TweenPlugin.Advance(0.1);
            Assert.False(handle.IsActive);
            Assert.Equal(0, completions);
            Assert.Equal(1, terminations);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void ReplacingTheAudioRuntimeCannotRetargetAnExistingPlayback()
    {
        WithVoice(voice =>
        {
            var handle = Volume(voice, 0).Play();
            var handleWait = handle.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.Advance(0.25);
            var replacement = CreateVoice();
            Assert.Equal(voice.Id, replacement.Id);
            TweenPlugin.Advance(0.25);
            Assert.Equal(TweenOutcome.TargetDestroyed, handleWait.Outcome());
            Assert.Equal(1f, replacement.Volume);
        });
    }

    [Fact]
    public void NamedAudioClipsSerializeAndPreviewRestoresOriginalValues()
    {
        WithVoice(voice =>
        {
            var clip = TweenClip
                .To(TweenTarget<float>.Named("volume"), 0f, 1, Manual)
                .Join(TweenClip.To(TweenTarget<float>.Named("pitch"), 2f, 1, Manual))
                .With(Manual);
            clip = TweenClip.Deserialize(clip.Serialize());
            var bindings = new TweenBindings()
                .BindTarget("volume", TweenTargets.AudioVolume(voice))
                .BindTarget("pitch", TweenTargets.AudioPitch(voice));
            using (var preview = TweenPreview.Begin(clip, bindings))
            {
                preview.Seek(0.5);
                Assert.Equal(0.5f, voice.Volume);
                Assert.Equal(1.5f, voice.PlaybackRate);
            }
            Assert.Equal(1f, voice.Volume);
            Assert.Equal(1f, voice.PlaybackRate);
            clip.Play(bindings);
            TweenPlugin.Advance(1);
            Assert.Equal(0f, voice.Volume);
            Assert.Equal(2f, voice.PlaybackRate);
        });
    }

    [Fact]
    public void AudioEndpointValidationUsesTheSharedNativeErrorContract()
    {
        WithVoice(voice =>
        {
            Assert.Equal(
                TweenError.MissingBinding,
                Assert.Throws<TweenException>(() => TweenTargets.AudioVolume(default)).Error
            );
            Assert.Equal(TweenError.InvalidValue, Assert.Throws<TweenException>(() => Volume(voice, -1).Play()).Error);
            Assert.Equal(
                TweenError.InvalidValue,
                Assert
                    .Throws<TweenException>(() =>
                        TweenClip.FromTo(TweenTargets.AudioPitch(voice), 0f, 1f, 1, Manual).Play()
                    )
                    .Error
            );
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    private static AudioVoice CreateVoice()
    {
        ulong id = NativeTestFixtures.acacia_test_tween_audio_voice();
        Assert.NotEqual(0ul, id);
        return new AudioVoice(checked((uint)(id - 1)));
    }

    private static void WithVoice(Action<AudioVoice> action)
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "tween audio adapters",
                "acacia_test_tween_audio_voice",
                "acacia_test_world_install"
            )
        )
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            action(CreateVoice());
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}

using Acacia.Engine;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests for <see cref="TimelineAudioClip"/> and its companion binder. The binder itself
/// calls into <see cref="AudioComponent"/> which requires live FFI, so this suite focuses on
/// the clip's construction shape and the early-out branches in the binder that can be
/// exercised with default <see cref="EntityRef"/>s.
/// </summary>
public class TimelineAudioClipTests
{
    [Fact]
    public void TimelineAudioClip_StoresTimingAndSoundReference()
    {
        var asset = AssetRef<AudioClipAsset>.From(AssetId.FromStableName("audio:cue"));
        var clip = new TimelineAudioClip(startTime: 1f, duration: 4f, asset);

        Assert.Equal(1f, clip.StartTime);
        Assert.Equal(4f, clip.Duration);
        Assert.Equal(asset, clip.Sound);
        Assert.Equal(0f, clip.FadeOutSeconds);
    }

    [Fact]
    public void TimelineAudioClip_FadeOutSeconds_IsSettable()
    {
        var clip = new TimelineAudioClip(0f, 2f, AssetRef<AudioClipAsset>.Empty)
        {
            FadeOutSeconds = 0.25f,
        };
        Assert.Equal(0.25f, clip.FadeOutSeconds);
    }

    [Fact]
    public void AudioTrackBinder_EmptySoundReference_NoOpOnEnter()
    {
        // Empty AssetRef hits the early-out before any FFI is touched. This is the realistic
        // shape an unassigned audio clip takes in the editor; the binder must not throw.
        var binder = new AudioTrackBinder();
        var clip = new TimelineAudioClip(0f, 1f, AssetRef<AudioClipAsset>.Empty);
        binder.OnClipEnter(default, clip);   // unassigned entity also short-circuits
    }

    [Fact]
    public void AudioTrackBinder_UnassignedEntity_ShortCircuits()
    {
        var binder = new AudioTrackBinder();
        var clip = new TimelineAudioClip(0f, 1f,
            AssetRef<AudioClipAsset>.From(AssetId.FromStableName("audio:something")));
        binder.OnClipEnter(default, clip);   // bits == 0, no FFI hit
        binder.OnClipExit(default, clip);
        binder.Evaluate(default, clip, 0f, 0f);
    }

    [Fact]
    public void AudioTrackBinder_NonAudioClipKind_IgnoredQuietly()
    {
        // Passed a generic TimelineClip; the cast fails and the binder returns without throwing.
        var binder = new AudioTrackBinder();
        binder.OnClipEnter(default, new TimelineClip(0f, 1f));
        binder.OnClipExit(default, new TimelineClip(0f, 1f));
    }
}

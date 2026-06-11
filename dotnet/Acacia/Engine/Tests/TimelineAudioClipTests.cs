using Acacia.Engine;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests for <see cref="TimelineAudioClip"/> and its companion binder. The binder itself
/// calls into <see cref="AudioSource3D"/> which requires live FFI, so this suite focuses on
/// the clip's construction shape and binder-side validation that can be exercised without
/// live FFI.
/// </summary>
public class TimelineAudioClipTests
{
    [Fact]
    public void TimelineAudioClip_StoresTimingAndSoundReference()
    {
        var asset = AssetRef<AudioClipAsset>.From(AssetId.FromStableName("audio:cue"));
        var clip = new TimelineAudioClip(new TimelineClipId("cue"), startTime: 1f, duration: 4f, asset);

        Assert.Equal(new TimelineClipId("cue"), clip.Id);
        Assert.Equal(1f, clip.StartTime);
        Assert.Equal(4f, clip.Duration);
        Assert.Equal(asset, clip.Sound);
        Assert.Equal(0f, clip.FadeOutSeconds);
    }

    [Fact]
    public void TimelineAudioClip_FadeOutSeconds_IsSettable()
    {
        var clip = new TimelineAudioClip(new TimelineClipId("cue"), 0f, 2f, AssetRef<AudioClipAsset>.Empty)
        {
            FadeOutSeconds = 0.25f,
        };
        Assert.Equal(0.25f, clip.FadeOutSeconds);
    }

    [Fact]
    public void AudioTrackBinder_EmptySoundReference_Throws()
    {
        var binder = new AudioTrackBinder();
        var clip = new TimelineAudioClip(new TimelineClipId("cue"), 0f, 1f, AssetRef<AudioClipAsset>.Empty);
        Assert.Throws<InvalidOperationException>(() => binder.OnClipEnter(default, clip));
    }

    [Fact]
    public void AudioTrackBinder_UnassignedEntity_Throws()
    {
        var binder = new AudioTrackBinder();
        var clip = new TimelineAudioClip(new TimelineClipId("cue"), 0f, 1f,
            AssetRef<AudioClipAsset>.From(AssetId.FromStableName("audio:something")));
        Assert.Throws<InvalidOperationException>(() => binder.OnClipEnter(default, clip));
        Assert.Throws<InvalidOperationException>(() => binder.OnClipExit(default, clip));
        binder.Evaluate(default, clip, 0f, 0f);
    }

    [Fact]
    public void AudioTrackBinder_NonAudioClipKind_Throws()
    {
        var binder = new AudioTrackBinder();
        var clip = Clip("not-audio", 0f, 1f);
        Assert.Throws<ArgumentException>(() => binder.OnClipEnter(default, clip));
        Assert.Throws<ArgumentException>(() => binder.OnClipExit(default, clip));
        Assert.Throws<ArgumentException>(() => binder.Evaluate(default, clip, 0f, 0f));
    }
}

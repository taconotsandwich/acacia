#nullable enable
using Acacia.Engine.Animation2D;

namespace Acacia.Engine.Timeline;

/// <summary>Clip payload for the <c>Animator2DSkin</c> timeline track.</summary>
internal sealed class TimelineAnimator2DSkinClip : TimelineClip
{
    public AssetRef<Skin2DAsset> Skin { get; }

    internal TimelineAnimator2DSkinClip(TimelineClipId id, float startTime, float duration, AssetRef<Skin2DAsset> skin)
        : base(id, startTime, duration)
    {
        Skin = skin;
    }
}

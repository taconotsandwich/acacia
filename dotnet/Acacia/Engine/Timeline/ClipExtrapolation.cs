namespace Acacia.Engine.Timeline;

/// <summary>
/// How a <see cref="TimelineCurveClip{T}"/> fills the time outside its
/// <c>[StartTime, StartTime + Duration)</c> range on its track.
/// </summary>
/// <remarks>
/// <para>
/// Extrapolation fills gaps only: a time inside any clip's range on the track is sampled from
/// the clips that contain it. The gap after a clip belongs to that clip's
/// <see cref="TimelineClip.PostExtrapolation"/> when set, else to the next clip's
/// <see cref="TimelineClip.PreExtrapolation"/>. The first clip's pre-extrapolation reaches back
/// to time 0 and the last clip's post-extrapolation has no end. A clip filling a gap contributes
/// full weight (times the player weight); its blend ramps apply only inside its range.
/// </para>
/// <para>
/// Each mode maps the clip's local time <c>u = (t - StartTime) * SpeedMultiplier</c> into its
/// local length <c>L = Duration * SpeedMultiplier</c>; the normalized time is the mapped local
/// time divided by <c>L</c>. Only curve clips with a positive local length extrapolate. The
/// validator rejects extrapolation on any other clip, a gap claimed by two clips, and a clip
/// that fills a gap on the side where it ramps its weight.
/// </para>
/// <para>
/// Spec: the design notes section 5.1.
/// </para>
/// </remarks>
public enum ClipExtrapolation : byte
{
    /// <summary>The clip produces no value outside its range.</summary>
    None = 0,

    /// <summary>Hold the boundary: local time 0 before the clip, <c>L</c> after it.</summary>
    Hold = 1,

    /// <summary>Repeat the clip: local time wraps into <c>[0, L)</c>.</summary>
    Loop = 2,

    /// <summary>
    /// Play the clip forward, then backward, then forward again: local time reflects between
    /// 0 and <c>L</c>.
    /// </summary>
    PingPong = 3,
}

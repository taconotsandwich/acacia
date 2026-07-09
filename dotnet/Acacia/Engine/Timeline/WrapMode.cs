namespace Acacia.Engine.Timeline;

/// <summary>
/// How a <c>TimelinePlayer</c> behaves when playback reaches the timeline's end.
/// </summary>
/// <remarks>
/// Spec: the design notes sections 8.1 and 8.3.
/// </remarks>
public enum WrapMode : byte
{
    /// <summary>Play once and stop at the end. Fires <c>OnFinished</c>.</summary>
    Once = 0,

    /// <summary>Loop back to the start when reaching the end. Clears fired sets on wrap.</summary>
    Loop = 1,

    /// <summary>Play forward, then backward, then forward, repeating.</summary>
    PingPong = 2,
}

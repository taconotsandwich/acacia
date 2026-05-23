namespace Acacia.Engine.Timeline;

/// <summary>
/// A named marker at a specific time on a timeline. Fires a callback (routed by
/// <see cref="Name"/>) when playback crosses it forward; does not re-fire on reverse seek.
/// </summary>
/// <remarks>
/// Unlike a method-call track, a signal is not bound to a specific component -- any subscriber
/// can listen for the named event. Spec: the design notes section 6.
/// </remarks>
public sealed class TimelineSignal
{
    /// <summary>Construct a signal at the given timeline-relative time.</summary>
    public TimelineSignal(float time, string name, string payload = "")
    {
        if (float.IsNaN(time) || float.IsInfinity(time))
            throw new ArgumentException("Signal time must be finite.", nameof(time));
        ArgumentException.ThrowIfNullOrEmpty(name);

        Time = time;
        Name = name;
        Payload = payload ?? string.Empty;
    }

    /// <summary>Time in seconds relative to the timeline's zero.</summary>
    public float Time { get; }

    /// <summary>Name used for routing to per-name subscribers.</summary>
    public string Name { get; }

    /// <summary>Optional opaque payload string. Parsed by the receiver.</summary>
    public string Payload { get; set; }
}

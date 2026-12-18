using Acacia.Engine.Window;

namespace Acacia.Engine.UI;

/// <summary>
/// One published semantic action: <see cref="Phase"/> of <see cref="Event"/>
/// on <see cref="Source"/>. <see cref="Frame"/> and <see cref="Sequence"/>
/// order actions across the whole presentation, and <see cref="Sequence"/> is
/// unique and strictly increasing for the life of the retained stream.
/// </summary>
public sealed record UIActionEvent(
    ulong Frame,
    ulong Sequence,
    ulong Window,
    UIElementId Source,
    UIEventId Event,
    UIEventPhase Phase,
    UIActionModifiers Modifiers,
    UIActionPayload Payload,
    string AuthoredId,
    UIElementId? CollectionView,
    UICollectionKey? CollectionKey
)
{
    /// <summary>
    /// The deepest element the action happened on. It is <see cref="Source"/>
    /// itself unless the record is the copy an ancestor asked for.
    /// </summary>
    public UIElementId Origin { get; init; } = Source;

    /// <summary>
    /// What the event names: a property identifier for a change, and zero for
    /// every event that names nothing.
    /// </summary>
    public uint Subject { get; init; }

    /// <summary>How the action reached its source during dispatch.</summary>
    internal UIDispatchPhase DispatchPhase { get; init; } = UIDispatchPhase.Target;

    /// <summary>Whether a listener can cancel what the action goes on to do.</summary>
    public bool Cancelable => Event.Cancelable(Phase);

    /// <summary>The property edited by an input or a change action.</summary>
    public UIPropertyId? Edited => Event is UIEventId.Input or UIEventId.Change ? (UIPropertyId)Subject : null;

    /// <summary>
    /// Whether this record reports <paramref name="phase"/> of
    /// <paramref name="event"/>. An event that happens at once, such as a
    /// click or a change, reports only its end, which is what is asked for
    /// when no phase is named.
    /// </summary>
    public bool Is(UIEventId @event, UIEventPhase phase = UIEventPhase.End) => Event == @event && Phase == phase;
}

using System.Collections.Immutable;
using System.Numerics;

namespace Acacia.Engine.UI;

/// <summary>
/// Where a read of the retained action stream starts. A consumer keeps its own
/// cursor and passes the previous read's <see cref="UiActionBatch.NextCursor"/>
/// back, so reading never drains the stream for anybody else.
/// </summary>
public readonly record struct UiActionCursor(ulong Value)
{
    /// <summary>The cursor a consumer that has read nothing yet starts from.</summary>
    public static UiActionCursor Start => default;
}

/// <summary>Identity of one element of a mounted UI document.</summary>
public readonly record struct UiElementId(ulong Slot, uint Generation)
{
    /// <summary>The identity no element ever has.</summary>
    public static UiElementId None => default;

    /// <summary>Whether this names no element.</summary>
    public bool IsNone => Slot == 0 && Generation == 0;
}

/// <summary>Modifier keys held down when an action occurred.</summary>
[Flags]
public enum UiActionModifiers : uint
{
    None = 0,
    Shift = 1u << 0,
    Control = 1u << 1,
    Alt = 1u << 2,
    Meta = 1u << 3,
}

/// <summary>Whether a collection key is an index or a name.</summary>
public enum UiCollectionKeyKind : uint
{
    Integer = 0,
    Text = 1,
}

/// <summary>Which of the canonical control value shapes a value carries.</summary>
public enum UiValueKind : uint
{
    None = 0,
    Boolean = 1,
    Integer = 2,
    Number = 3,
    Text = 4,
    Color = 5,
    AssetId = 6,
    CollectionKey = 7,
    CollectionKeys = 8,
    Vec2 = 9,
    Vec3 = 10,
    Vec4 = 11,
}

/// <summary>Which payload an action carries. One kind per action.</summary>
public enum UiActionPayloadKind : uint
{
    None = 0,
    Mount = 1,
    Pointer = 2,
    Scroll = 3,
    Pinch = 4,
    Focus = 5,
    Value = 6,
    Command = 7,
    Drag = 8,
    Popup = 9,
    Wheel = 10,
}

/// <summary>
/// Why a popup opened or closed. A popup opens for one of the first five
/// reasons and closes for the first or one of the last seven.
/// </summary>
public enum UiPopupReason : uint
{
    Programmatic = 0,
    Invoke = 1,
    ContextPointer = 2,
    Focus = 3,
    Hover = 4,
    Submit = 5,
    Cancel = 6,
    ClickAway = 7,
    Escape = 8,
    FocusLost = 9,
    OwnerUnmounted = 10,
    Replaced = 11,
}

/// <summary>Why an action-stream read could not be served.</summary>
public enum UiActionReadErrorKind : uint
{
    InvalidCursor = 0,
    CursorOverrun = 1,
}

/// <summary>One key of a collection-valued control.</summary>
public readonly record struct UiCollectionKey(UiCollectionKeyKind Kind, long Integer, string Text)
{
    /// <summary>The canonical <see cref="global::Acacia.Engine.ValueShape"/> carried by this key.</summary>
    public global::Acacia.Engine.ValueShape ValueShape =>
        Kind == UiCollectionKeyKind.Integer
            ? global::Acacia.Engine.ValueShape.Int
            : global::Acacia.Engine.ValueShape.String;
}

/// <summary>
/// Everything a pointer action reports about the pointer itself.
/// <paramref name="Window"/> and <paramref name="Delta"/> are logical window
/// units and <paramref name="Pressure"/> is in [0, 1].
/// </summary>
public readonly record struct UiPointerFacts(
    ulong Pointer,
    UiPointerType PointerType,
    UiPointerButton Button,
    UiPointerButtons Buttons,
    Vector2 Window,
    Vector2 Delta,
    float Pressure,
    uint ClickCount);

/// <summary>One canonical typed control value. The hierarchy is closed.</summary>
public abstract record UiValue
{
    private UiValue()
    {
    }

    /// <summary>Which shape this value has.</summary>
    public abstract UiValueKind Kind { get; }

    /// <summary>
    /// The canonical <see cref="global::Acacia.Engine.ValueShape"/> this value projects onto,
    /// or <see langword="null"/> when empty.
    /// </summary>
    public global::Acacia.Engine.ValueShape? ValueShape => this switch
    {
        None => null,
        Boolean => global::Acacia.Engine.ValueShape.Bool,
        Integer => global::Acacia.Engine.ValueShape.Int,
        Number => global::Acacia.Engine.ValueShape.Float,
        Text => global::Acacia.Engine.ValueShape.String,
        Color => global::Acacia.Engine.ValueShape.Color,
        AssetId => global::Acacia.Engine.ValueShape.Asset,
        CollectionKey(var key) => key.ValueShape,
        CollectionKeys => global::Acacia.Engine.ValueShape.List,
        Vec2 => global::Acacia.Engine.ValueShape.Vec2,
        Vec3 => global::Acacia.Engine.ValueShape.Vec3,
        Vec4 => global::Acacia.Engine.ValueShape.Vec4,
        _ => null,
    };

    /// <summary>The control has no value.</summary>
    public sealed record None : UiValue
    {
        /// <summary>The only absent value there is.</summary>
        public static None Instance { get; } = new();

        /// <inheritdoc />
        public override UiValueKind Kind => UiValueKind.None;
    }

    /// <summary>A checked or unchecked state.</summary>
    public sealed record Boolean(bool Value) : UiValue
    {
        /// <inheritdoc />
        public override UiValueKind Kind => UiValueKind.Boolean;
    }

    /// <summary>A whole number.</summary>
    public sealed record Integer(long Value) : UiValue
    {
        /// <inheritdoc />
        public override UiValueKind Kind => UiValueKind.Integer;
    }

    /// <summary>A finite real number.</summary>
    public sealed record Number(double Value) : UiValue
    {
        /// <inheritdoc />
        public override UiValueKind Kind => UiValueKind.Number;
    }

    /// <summary>UTF-8 text.</summary>
    public sealed record Text(string Value) : UiValue
    {
        /// <inheritdoc />
        public override UiValueKind Kind => UiValueKind.Text;
    }

    /// <summary>An authored sRGB RGBA color.</summary>
    public sealed record Color(Mathematics.Color Value) : UiValue
    {
        /// <inheritdoc />
        public override UiValueKind Kind => UiValueKind.Color;
    }

    /// <summary>An asset identifier.</summary>
    public sealed record AssetId(Guid Value) : UiValue
    {
        /// <inheritdoc />
        public override UiValueKind Kind => UiValueKind.AssetId;
    }

    /// <summary>One selected collection key.</summary>
    public sealed record CollectionKey(UiCollectionKey Value) : UiValue
    {
        /// <inheritdoc />
        public override UiValueKind Kind => UiValueKind.CollectionKey;
    }

    /// <summary>Several selected collection keys.</summary>
    public sealed record CollectionKeys(ImmutableArray<UiCollectionKey> Values) : UiValue
    {
        /// <inheritdoc />
        public override UiValueKind Kind => UiValueKind.CollectionKeys;
    }

    /// <summary>A two-component float vector.</summary>
    public sealed record Vec2(Vector2 Value) : UiValue
    {
        /// <inheritdoc />
        public override UiValueKind Kind => UiValueKind.Vec2;
    }

    /// <summary>A three-component float vector.</summary>
    public sealed record Vec3(Vector3 Value) : UiValue
    {
        /// <inheritdoc />
        public override UiValueKind Kind => UiValueKind.Vec3;
    }

    /// <summary>A four-component float vector.</summary>
    public sealed record Vec4(Vector4 Value) : UiValue
    {
        /// <inheritdoc />
        public override UiValueKind Kind => UiValueKind.Vec4;
    }
}

/// <summary>
/// Everything an action reports beyond its envelope. The hierarchy is closed
/// and each published <see cref="UiEventId"/> and <see cref="UiEventPhase"/>
/// pair permits exactly one case, so a decoded action never carries a payload
/// that does not belong to it.
/// </summary>
public abstract record UiActionPayload
{
    private UiActionPayload()
    {
    }

    /// <summary>Which payload this is.</summary>
    public abstract UiActionPayloadKind Kind { get; }

    /// <summary>Nothing beyond the envelope.</summary>
    public sealed record None : UiActionPayload
    {
        /// <inheritdoc />
        public override UiActionPayloadKind Kind => UiActionPayloadKind.None;
    }

    /// <summary>The generation the element was mounted with.</summary>
    public sealed record Mount(uint MountedGeneration) : UiActionPayload
    {
        /// <inheritdoc />
        public override UiActionPayloadKind Kind => UiActionPayloadKind.Mount;
    }

    /// <summary>
    /// The pointer behind a hover, press, click, tap or pan. A pan's start, end
    /// and cancel carry a zero delta.
    /// </summary>
    public sealed record Pointer(UiPointerFacts Facts) : UiActionPayload
    {
        /// <inheritdoc />
        public override UiActionPayloadKind Kind => UiActionPayloadKind.Pointer;
    }

    /// <summary>A wheel or trackpad scroll, in logical window units.</summary>
    public sealed record Scroll(Vector2 Delta) : UiActionPayload
    {
        /// <inheritdoc />
        public override UiActionPayloadKind Kind => UiActionPayloadKind.Scroll;
    }

    /// <summary>Wheel deltas and the pointer at which they occurred.</summary>
    public sealed record Wheel(UiPointerFacts Facts, Vector2 Delta, UiWheelDeltaMode DeltaMode) : UiActionPayload
    {
        /// <inheritdoc />
        public override UiActionPayloadKind Kind => UiActionPayloadKind.Wheel;
    }

    /// <summary>A pinch gesture, relative to where the gesture started.</summary>
    public sealed record Pinch(Vector2 Center, float Scale, float RotationRadians) : UiActionPayload
    {
        /// <inheritdoc />
        public override UiActionPayloadKind Kind => UiActionPayloadKind.Pinch;
    }

    /// <summary>Focus or blur, naming the other side of the move when there is one.</summary>
    public sealed record Focus(UiElementId? Related) : UiActionPayload
    {
        /// <inheritdoc />
        public override UiActionPayloadKind Kind => UiActionPayloadKind.Focus;
    }

    /// <summary>
    /// The new value of the property the action's
    /// <see cref="UiActionEvent.Subject"/> names.
    /// </summary>
    public sealed record Value(UiValue Data) : UiActionPayload
    {
        /// <inheritdoc />
        public override UiActionPayloadKind Kind => UiActionPayloadKind.Value;
    }

    /// <summary>An authored semantic command, submit or cancel.</summary>
    public sealed record Command(UiActionId Action, UiValue? Argument) : UiActionPayload
    {
        /// <inheritdoc />
        public override UiActionPayloadKind Kind => UiActionPayloadKind.Command;
    }

    /// <summary>A drag or drop.</summary>
    public sealed record Drag(
        UiElementId Source,
        UiElementId? Target,
        UiPointerFacts Facts,
        UiValue Data) : UiActionPayload
    {
        /// <inheritdoc />
        public override UiActionPayloadKind Kind => UiActionPayloadKind.Drag;
    }

    /// <summary>A popup opened or closed.</summary>
    public sealed record Popup(UiElementId Element, UiPopupReason Reason) : UiActionPayload
    {
        /// <inheritdoc />
        public override UiActionPayloadKind Kind => UiActionPayloadKind.Popup;
    }
}

/// <summary>
/// One published semantic action: <see cref="Phase"/> of <see cref="Event"/>
/// on <see cref="Source"/>. <see cref="Frame"/> and <see cref="Sequence"/>
/// order actions across the whole presentation, and <see cref="Sequence"/> is
/// unique and strictly increasing for the life of the retained stream.
/// </summary>
public sealed record UiActionEvent(
    ulong Frame,
    ulong Sequence,
    ulong Window,
    UiElementId Source,
    UiEventId Event,
    UiEventPhase Phase,
    UiActionModifiers Modifiers,
    UiActionPayload Payload,
    string AuthoredId,
    UiElementId? CollectionView,
    UiCollectionKey? CollectionKey)
{
    /// <summary>
    /// The deepest element the action happened on. It is <see cref="Source"/>
    /// itself unless the record is the copy an ancestor asked for.
    /// </summary>
    public UiElementId Origin { get; init; } = Source;

    /// <summary>
    /// What the event names: a property identifier for a change, and zero for
    /// every event that names nothing.
    /// </summary>
    public uint Subject { get; init; }

    /// <summary>How the action reached its source during dispatch.</summary>
    public UiDispatchPhase DispatchPhase { get; init; } = UiDispatchPhase.Target;

    /// <summary>Whether a listener can cancel what the action goes on to do.</summary>
    public bool Cancelable => Event.Cancelable(Phase);

    /// <summary>The property edited by an input or a change action.</summary>
    public UiPropertyId? Edited => Event is UiEventId.Input or UiEventId.Change ? (UiPropertyId)Subject : null;

    /// <summary>
    /// Whether this record reports <paramref name="phase"/> of
    /// <paramref name="event"/>. An event that happens at once, such as a
    /// click or a change, reports only its end, which is what is asked for
    /// when no phase is named.
    /// </summary>
    public bool Is(UiEventId @event, UiEventPhase phase = UiEventPhase.End) =>
        Event == @event && Phase == phase;
}

/// <summary>Why an action-stream read could not be served. The hierarchy is closed.</summary>
public abstract record UiActionReadError
{
    private UiActionReadError()
    {
    }

    /// <summary>Which read failure this is.</summary>
    public abstract UiActionReadErrorKind Kind { get; }

    /// <summary>The cursor was never issued by this stream.</summary>
    public sealed record InvalidCursor : UiActionReadError
    {
        /// <summary>The only invalid-cursor failure there is.</summary>
        public static InvalidCursor Instance { get; } = new();

        /// <inheritdoc />
        public override UiActionReadErrorKind Kind => UiActionReadErrorKind.InvalidCursor;
    }

    /// <summary>
    /// The cursor is older than the retained window, so actions the consumer
    /// never saw have already been dropped. Reading from
    /// <paramref name="OldestAvailable"/> resumes without silence.
    /// </summary>
    public sealed record CursorOverrun(UiActionCursor OldestAvailable, ulong OldestFrame)
        : UiActionReadError
    {
        /// <inheritdoc />
        public override UiActionReadErrorKind Kind => UiActionReadErrorKind.CursorOverrun;
    }
}

/// <summary>
/// One contiguous read of the retained action stream. When
/// <see cref="Error"/> is present the batch carries no events.
/// </summary>
public sealed partial record UiActionBatch(
    UiActionCursor FirstCursor,
    UiActionCursor NextCursor,
    UiActionReadError? Error,
    ImmutableArray<UiActionEvent> Events);


/// <summary>Identity of a registered UI listener.</summary>
public readonly record struct UiListenerId
{
    internal UiListenerId(ulong value) => Value = value;

    public ulong Value { get; }
}

public readonly record struct UiListenerOptions(bool Capture = false, bool Passive = false, bool Once = false);

public delegate void UiListener(UiEvent uiEvent);

/// <summary>The event delivered to one synchronous listener.</summary>
public sealed class UiEvent
{
    internal const uint Canceled = 1;
    internal const uint Stopped = 2;
    internal const uint Immediate = 4;

    private readonly bool _passive;

    internal UiEvent(UiActionEvent action, bool passive, uint outcome)
    {
        Action = action;
        _passive = passive;
        Outcome = outcome;
    }

    internal uint Outcome { get; private set; }
    public UiActionEvent Action { get; }
    public UiDispatchPhase DispatchPhase => Action.DispatchPhase;
    public UiElementId Target => Action.Origin;
    public UiElementId CurrentTarget => Action.Source;
    public bool Bubbles => Action.Event.Bubbles(Action.Phase);
    public bool Cancelable => Action.Cancelable;
    public bool DefaultPrevented => (Outcome & Canceled) != 0;

    public void PreventDefault()
    {
        if (!_passive && Cancelable)
            Outcome |= Canceled;
    }

    public void StopPropagation() => Outcome |= Stopped;
    public void StopImmediatePropagation() => Outcome |= Stopped | Immediate;
}

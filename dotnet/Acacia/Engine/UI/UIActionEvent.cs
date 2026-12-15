using System.Collections.Immutable;
using System.Numerics;

namespace Acacia.Engine.UI;

/// <summary>
/// Where a read of the retained action stream starts. A consumer keeps its own
/// cursor and passes the previous read's <see cref="UIActionBatch.NextCursor"/>
/// back, so reading never drains the stream for anybody else.
/// </summary>
public readonly record struct UIActionCursor(ulong Value)
{
    /// <summary>The cursor a consumer that has read nothing yet starts from.</summary>
    public static UIActionCursor Start => default;
}

/// <summary>Identity of one element of a mounted UI document.</summary>
public readonly record struct UIElementId(ulong Slot, uint Generation)
{
    /// <summary>The identity no element ever has.</summary>
    public static UIElementId None => default;

    /// <summary>Whether this names no element.</summary>
    public bool IsNone => Slot == 0 && Generation == 0;
}

/// <summary>Modifier keys held down when an action occurred.</summary>
[Flags]
public enum UIActionModifiers : uint
{
    None = 0,
    Shift = 1u << 0,
    Control = 1u << 1,
    Alt = 1u << 2,
    Meta = 1u << 3,
}

/// <summary>Whether a collection key is an index or a name.</summary>
public enum UICollectionKeyKind : uint
{
    Integer = 0,
    Text = 1,
}

/// <summary>Which of the canonical control value shapes a value carries.</summary>
public enum UIValueKind : uint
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
public enum UIActionPayloadKind : uint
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
public enum UIPopupReason : uint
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
public enum UIActionReadErrorKind : uint
{
    InvalidCursor = 0,
    CursorOverrun = 1,
}

/// <summary>One key of a collection-valued control.</summary>
public readonly record struct UICollectionKey(UICollectionKeyKind Kind, long Integer, string Text)
{
    /// <summary>The canonical <see cref="global::Acacia.Engine.ValueShape"/> carried by this key.</summary>
    public global::Acacia.Engine.ValueShape ValueShape =>
        Kind == UICollectionKeyKind.Integer
            ? global::Acacia.Engine.ValueShape.Int
            : global::Acacia.Engine.ValueShape.String;
}

/// <summary>
/// Everything a pointer action reports about the pointer itself.
/// <paramref name="Window"/> and <paramref name="Delta"/> are logical window
/// units and <paramref name="Pressure"/> is in [0, 1].
/// </summary>
public readonly record struct UIPointerFacts(
    ulong Pointer,
    UIPointerType PointerType,
    UIPointerButton Button,
    UIPointerButtons Buttons,
    Vector2 Window,
    Vector2 Delta,
    float Pressure,
    uint ClickCount);

/// <summary>One canonical typed control value. The hierarchy is closed.</summary>
public abstract record UIValue
{
    private UIValue()
    {
    }

    /// <summary>Which shape this value has.</summary>
    public abstract UIValueKind Kind { get; }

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
    public sealed record None : UIValue
    {
        /// <summary>The only absent value there is.</summary>
        public static None Instance { get; } = new();

        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.None;
    }

    /// <summary>A checked or unchecked state.</summary>
    public sealed record Boolean(bool Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Boolean;
    }

    /// <summary>A whole number.</summary>
    public sealed record Integer(long Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Integer;
    }

    /// <summary>A finite real number.</summary>
    public sealed record Number(double Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Number;
    }

    /// <summary>UTF-8 text.</summary>
    public sealed record Text(string Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Text;
    }

    /// <summary>An authored sRGB RGBA color.</summary>
    public sealed record Color(Mathematics.Color Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Color;
    }

    /// <summary>An asset identifier.</summary>
    public sealed record AssetId(Guid Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.AssetId;
    }

    /// <summary>One selected collection key.</summary>
    public sealed record CollectionKey(UICollectionKey Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.CollectionKey;
    }

    /// <summary>Several selected collection keys.</summary>
    public sealed record CollectionKeys(ImmutableArray<UICollectionKey> Values) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.CollectionKeys;
    }

    /// <summary>A two-component float vector.</summary>
    public sealed record Vec2(Vector2 Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Vec2;
    }

    /// <summary>A three-component float vector.</summary>
    public sealed record Vec3(Vector3 Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Vec3;
    }

    /// <summary>A four-component float vector.</summary>
    public sealed record Vec4(Vector4 Value) : UIValue
    {
        /// <inheritdoc />
        public override UIValueKind Kind => UIValueKind.Vec4;
    }
}

/// <summary>
/// Everything an action reports beyond its envelope. The hierarchy is closed
/// and each published <see cref="UIEventId"/> and <see cref="UIEventPhase"/>
/// pair permits exactly one case, so a decoded action never carries a payload
/// that does not belong to it.
/// </summary>
public abstract record UIActionPayload
{
    private UIActionPayload()
    {
    }

    /// <summary>Which payload this is.</summary>
    public abstract UIActionPayloadKind Kind { get; }

    /// <summary>Nothing beyond the envelope.</summary>
    public sealed record None : UIActionPayload
    {
        /// <inheritdoc />
        public override UIActionPayloadKind Kind => UIActionPayloadKind.None;
    }

    /// <summary>The generation the element was mounted with.</summary>
    public sealed record Mount(uint MountedGeneration) : UIActionPayload
    {
        /// <inheritdoc />
        public override UIActionPayloadKind Kind => UIActionPayloadKind.Mount;
    }

    /// <summary>
    /// The pointer behind a hover, press, click, tap or pan. A pan's start, end
    /// and cancel carry a zero delta.
    /// </summary>
    public sealed record Pointer(UIPointerFacts Facts) : UIActionPayload
    {
        /// <inheritdoc />
        public override UIActionPayloadKind Kind => UIActionPayloadKind.Pointer;
    }

    /// <summary>A wheel or trackpad scroll, in logical window units.</summary>
    public sealed record Scroll(Vector2 Delta) : UIActionPayload
    {
        /// <inheritdoc />
        public override UIActionPayloadKind Kind => UIActionPayloadKind.Scroll;
    }

    /// <summary>Wheel deltas and the pointer at which they occurred.</summary>
    public sealed record Wheel(UIPointerFacts Facts, Vector2 Delta, UIWheelDeltaMode DeltaMode) : UIActionPayload
    {
        /// <inheritdoc />
        public override UIActionPayloadKind Kind => UIActionPayloadKind.Wheel;
    }

    /// <summary>A pinch gesture, relative to where the gesture started.</summary>
    public sealed record Pinch(Vector2 Center, float Scale, float RotationRadians) : UIActionPayload
    {
        /// <inheritdoc />
        public override UIActionPayloadKind Kind => UIActionPayloadKind.Pinch;
    }

    /// <summary>Focus or blur, naming the other side of the move when there is one.</summary>
    public sealed record Focus(UIElementId? Related) : UIActionPayload
    {
        /// <inheritdoc />
        public override UIActionPayloadKind Kind => UIActionPayloadKind.Focus;
    }

    /// <summary>
    /// The new value of the property the action's
    /// <see cref="UIActionEvent.Subject"/> names.
    /// </summary>
    public sealed record Value(UIValue Data) : UIActionPayload
    {
        /// <inheritdoc />
        public override UIActionPayloadKind Kind => UIActionPayloadKind.Value;
    }

    /// <summary>An authored semantic command, submit or cancel.</summary>
    public sealed record Command(UIActionId Action, UIValue? Argument) : UIActionPayload
    {
        /// <inheritdoc />
        public override UIActionPayloadKind Kind => UIActionPayloadKind.Command;
    }

    /// <summary>A drag or drop.</summary>
    public sealed record Drag(
        UIElementId Source,
        UIElementId? Target,
        UIPointerFacts Facts,
        UIValue Data) : UIActionPayload
    {
        /// <inheritdoc />
        public override UIActionPayloadKind Kind => UIActionPayloadKind.Drag;
    }

    /// <summary>A popup opened or closed.</summary>
    public sealed record Popup(UIElementId Element, UIPopupReason Reason) : UIActionPayload
    {
        /// <inheritdoc />
        public override UIActionPayloadKind Kind => UIActionPayloadKind.Popup;
    }
}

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
    UICollectionKey? CollectionKey)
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
    public UIDispatchPhase DispatchPhase { get; init; } = UIDispatchPhase.Target;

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
    public bool Is(UIEventId @event, UIEventPhase phase = UIEventPhase.End) =>
        Event == @event && Phase == phase;
}

/// <summary>Why an action-stream read could not be served. The hierarchy is closed.</summary>
public abstract record UIActionReadError
{
    private UIActionReadError()
    {
    }

    /// <summary>Which read failure this is.</summary>
    public abstract UIActionReadErrorKind Kind { get; }

    /// <summary>The cursor was never issued by this stream.</summary>
    public sealed record InvalidCursor : UIActionReadError
    {
        /// <summary>The only invalid-cursor failure there is.</summary>
        public static InvalidCursor Instance { get; } = new();

        /// <inheritdoc />
        public override UIActionReadErrorKind Kind => UIActionReadErrorKind.InvalidCursor;
    }

    /// <summary>
    /// The cursor is older than the retained window, so actions the consumer
    /// never saw have already been dropped. Reading from
    /// <paramref name="OldestAvailable"/> resumes without silence.
    /// </summary>
    public sealed record CursorOverrun(UIActionCursor OldestAvailable, ulong OldestFrame)
        : UIActionReadError
    {
        /// <inheritdoc />
        public override UIActionReadErrorKind Kind => UIActionReadErrorKind.CursorOverrun;
    }
}

/// <summary>
/// One contiguous read of the retained action stream. When
/// <see cref="Error"/> is present the batch carries no events.
/// </summary>
public sealed partial record UIActionBatch(
    UIActionCursor FirstCursor,
    UIActionCursor NextCursor,
    UIActionReadError? Error,
    ImmutableArray<UIActionEvent> Events);


/// <summary>Identity of a registered UI listener.</summary>
public readonly record struct UIListenerId
{
    internal UIListenerId(ulong value) => Value = value;

    public ulong Value { get; }
}

public readonly record struct UIListenerOptions(bool Capture = false, bool Passive = false, bool Once = false);

public delegate void UIListener(UIEvent uiEvent);

/// <summary>The event delivered to one synchronous listener.</summary>
public sealed class UIEvent
{
    internal const uint Canceled = 1;
    internal const uint Stopped = 2;
    internal const uint Immediate = 4;

    private readonly bool _passive;

    internal UIEvent(UIActionEvent action, bool passive, uint outcome)
    {
        Action = action;
        _passive = passive;
        Outcome = outcome;
    }

    internal uint Outcome { get; private set; }
    public UIActionEvent Action { get; }
    public UIDispatchPhase DispatchPhase => Action.DispatchPhase;
    public UIElementId Target => Action.Origin;
    public UIElementId CurrentTarget => Action.Source;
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

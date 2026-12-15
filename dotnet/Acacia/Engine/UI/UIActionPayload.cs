using System.Numerics;

namespace Acacia.Engine.UI;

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

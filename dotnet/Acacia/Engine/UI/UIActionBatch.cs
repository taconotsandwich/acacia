using System.Collections.Immutable;

namespace Acacia.Engine.UI;

/// <summary>
/// One contiguous read of the retained action stream. When
/// <see cref="Error"/> is present the batch carries no events.
/// </summary>
internal sealed partial record UIActionBatch(
    UIActionCursor FirstCursor,
    UIActionCursor NextCursor,
    UIActionReadError? Error,
    ImmutableArray<UIActionEvent> Events
)
{
    public static UIActionBatch Decode(ReadOnlySpan<byte> message) => UIWire.DecodeActions(message);
}

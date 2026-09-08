namespace Acacia.Engine.UI;
public sealed partial record UiActionBatch
{
    public static UiActionBatch Decode(ReadOnlySpan<byte> message) => UiWire.DecodeActions(message);
}

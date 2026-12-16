namespace Acacia.Engine.UI;

internal sealed partial record UIActionBatch
{
    public static UIActionBatch Decode(ReadOnlySpan<byte> message) => UIWire.DecodeActions(message);
}

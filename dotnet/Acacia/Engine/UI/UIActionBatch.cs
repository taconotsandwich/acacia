namespace Acacia.Engine.UI;

public sealed partial record UIActionBatch
{
    public static UIActionBatch Decode(ReadOnlySpan<byte> message) => UIWire.DecodeActions(message);
}

namespace Acacia.Engine;

internal sealed class NativeScriptPacketExchange : IScriptPacketExchange
{
    internal static NativeScriptPacketExchange Instance { get; } = new();

    private NativeScriptPacketExchange()
    {
    }

    public unsafe uint Exchange(Span<byte> packet)
    {
        fixed (byte* packetPointer = packet)
        {
            return NativeMethods.acacia_script_exchange(
                (IntPtr)packetPointer,
                checked((uint)packet.Length));
        }
    }
}

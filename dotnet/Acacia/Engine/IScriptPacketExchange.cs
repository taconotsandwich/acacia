namespace Acacia.Engine;

internal interface IScriptPacketExchange
{
    uint Exchange(Span<byte> packet);
}

namespace Acacia.Engine.Tests;

internal sealed partial class DispatchPacketFatalScript : AcaciaScript, IAwake
{
    public void Awake() => throw EngineAccessException.OffThread(GetType(), 1, 1);
}

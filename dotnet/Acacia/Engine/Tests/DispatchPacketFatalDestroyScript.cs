namespace Acacia.Engine.Tests;

internal sealed partial class DispatchPacketFatalDestroyScript : AcaciaScript, IOnDestroy
{
    internal static int DestroyCount;

    public void OnDestroy()
    {
        DestroyCount++;
        throw new ScriptDispatchFatalException("later fatal destroy");
    }
}

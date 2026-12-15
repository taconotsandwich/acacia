namespace Acacia.Engine.Tests;

internal sealed partial class DispatchPacketFatalDisableScript : AcaciaScript, IOnDisable
{
    public void OnDisable() => throw new ScriptDispatchFatalException("first fatal disable");
}

namespace Acacia.Engine.Tests;

internal sealed partial class DispatchPacketOrdinaryScript : AcaciaScript, IAwake
{
    public void Awake() => throw new InvalidOperationException("contained user failure");
}

namespace Acacia.Engine.Tests;

internal sealed partial class DispatchPacketCountingScript : AcaciaScript, IAwake
{
    internal static int AwakeCount;

    public void Awake() => AwakeCount++;
}

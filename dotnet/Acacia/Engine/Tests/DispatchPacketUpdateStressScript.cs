namespace Acacia.Engine.Tests;

internal sealed partial class DispatchPacketUpdateStressScript : AcaciaScript, IUpdate
{
    internal static int UpdateCount;

    public void Update() => UpdateCount++;
}

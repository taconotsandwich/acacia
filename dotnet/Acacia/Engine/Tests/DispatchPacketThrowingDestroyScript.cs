namespace Acacia.Engine.Tests;

internal sealed partial class DispatchPacketThrowingDestroyScript : AcaciaScript, IOnDestroy
{
    public void OnDestroy() => throw new InvalidOperationException("contained destroy failure");
}

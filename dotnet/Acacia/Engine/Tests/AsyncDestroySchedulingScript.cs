namespace Acacia.Engine.Tests;

internal sealed partial class AsyncDestroySchedulingScript : AcaciaScript, IOnDestroy
{
    internal static bool ContinuationRan;

    public void OnDestroy()
    {
        var continuation = new PendingContinuation(() => true, Entity.Inner.Bits);
        continuation.Register(() => ContinuationRan = true);
        ContinuationScheduler.Add(continuation);
    }
}

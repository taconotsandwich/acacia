namespace Acacia.Engine;

internal sealed class CompletedContinuation : IContinuation
{
    public bool IsCompleted => true;

    public void Register(Action continuation) => continuation();
}

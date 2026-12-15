namespace Acacia.Engine;

internal interface IContinuation
{
    bool IsCompleted { get; }
    void Register(Action continuation);
}

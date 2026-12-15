namespace Acacia.Engine;

internal sealed class CompletedValueContinuation<T> : IResultContinuation<T>
{
    private readonly T _value;

    public CompletedValueContinuation(T value)
    {
        _value = value;
    }

    public bool IsCompleted => true;

    public void Register(Action continuation) => continuation();

    public T GetResult() => _value;
}

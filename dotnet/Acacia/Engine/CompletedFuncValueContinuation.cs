namespace Acacia.Engine;

internal sealed class CompletedFuncValueContinuation<T> : IResultContinuation<T>
{
    private readonly Func<T> _value;

    public CompletedFuncValueContinuation(Func<T> value)
    {
        _value = value;
    }

    public bool IsCompleted => true;

    public void Register(Action continuation) => continuation();

    public T GetResult() => _value();
}

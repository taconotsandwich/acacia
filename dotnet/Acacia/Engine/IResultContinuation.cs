namespace Acacia.Engine;

internal interface IResultContinuation<T> : IContinuation
{
    T GetResult();
}

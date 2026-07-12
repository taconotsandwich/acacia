namespace Acacia.Engine;

internal interface IScriptDispatchFatal
{
}

internal sealed class ScriptDispatchFatalException : InvalidOperationException, IScriptDispatchFatal
{
    internal ScriptDispatchFatalException(string message)
        : base(message)
    {
    }

    internal ScriptDispatchFatalException(string message, Exception innerException)
        : base(message, innerException)
    {
    }
}

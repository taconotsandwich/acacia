namespace Acacia.Engine;

public static partial class ScriptBridge
{
    // ExecutionContext carries this ownership through async methods. Registering
    // an engine awaiter captures the scope token without changing its scheduler.
    public static IDisposable BeginContinuationScope(CancellationToken cancellationToken) =>
        ScriptContinuationScope.Enter(cancellationToken);
}

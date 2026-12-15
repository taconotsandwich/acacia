namespace Acacia.Engine.Tests;

[ExecutionOrder(5)]
internal sealed partial class InputDebuggerLateScript : AcaciaScript
{
    internal Action Visit { get; init; } = static () => { };

    internal void Handle() => Visit();
}

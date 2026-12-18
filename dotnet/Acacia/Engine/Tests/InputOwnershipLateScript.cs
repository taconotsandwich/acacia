using Acacia.Engine.Input;

namespace Acacia.Engine.Tests;

[ExecutionOrder(5)]
internal sealed partial class InputOwnershipLateScript : AcaciaScript
{
    internal List<string> Log { get; init; } = new();

    internal void OnJump(in InputActionContext<bool> context) => Log.Add("late");
}

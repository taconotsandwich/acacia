using Acacia.Engine.Input;

namespace Acacia.Engine.Tests;

/// Appends its label to a log on each Jump start.
internal sealed partial class InputOwnershipListenerScript : AcaciaScript
{
    internal string Label { get; init; } = "";
    internal List<string> Log { get; init; } = new();

    internal void OnJump(in InputActionContext<bool> context) => Log.Add(Label);
}

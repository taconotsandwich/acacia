using Acacia.Engine.Input;

namespace Acacia.Engine.Tests;

/// Subscribes from Awake a lambda that captures a local, so the delegate
/// targets a closure instead of the script.
internal sealed partial class InputOwnershipAwakeScript : AcaciaScript, IAwake
{
    internal int Starts { get; private set; }

    public void Awake()
    {
        int step = 1;
        InputHandlerOwnershipTests.Jump().Started += (in InputActionContext<bool> context) => Starts += step;
    }
}

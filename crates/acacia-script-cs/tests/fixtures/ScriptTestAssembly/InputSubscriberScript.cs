using Acacia.Engine;
using Acacia.Engine.Input;

namespace ScriptTestAssembly;

/// <summary>Subscribes to <c>Gameplay/Jump</c> from <c>Awake</c> and counts its starts.</summary>
public partial class InputSubscriberScript : AcaciaScript, IAwake
{
    public int AwakeCount;
    public int JumpStarts;

    public void Awake()
    {
        AwakeCount++;
        JumpControls.For(Input.PrimaryUser).Gameplay.Jump.Started += OnJumpStarted;
    }

    private void OnJumpStarted(in InputActionContext<bool> context) => JumpStarts++;
}

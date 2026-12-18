using Acacia.Engine;
using Acacia.Engine.Input;

namespace ScriptTestAssembly;

/// <summary>Records how many updates ran before each <c>Gameplay/Jump</c> start, to place action events in the frame.</summary>
public partial class InputTimingScript : AcaciaScript, IAwake, IUpdate
{
    public int UpdateCount;
    public int JumpStarts;
    public int UpdatesBeforeJump;

    public void Awake() => JumpControls.For(Input.PrimaryUser).Gameplay.Jump.Started += OnJumpStarted;

    private void OnJumpStarted(in InputActionContext<bool> context)
    {
        JumpStarts++;
        UpdatesBeforeJump = UpdateCount;
    }

    public void Update() => UpdateCount++;
}

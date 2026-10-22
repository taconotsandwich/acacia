using Acacia.Engine;

namespace ScriptTestAssembly;

/// <summary>Subscribes to <c>Gameplay/Jump</c> from <c>Awake</c> and counts its starts.</summary>
public partial class InputSubscriberScript : AcaciaScript, IAwake
{
    public int AwakeCount;
    public int JumpStarts;

    public void Awake()
    {
        AwakeCount++;
        Input.ResolveAction("Gameplay/Jump", InputValueKind.Button).OnStarted(_ => JumpStarts++);
    }
}

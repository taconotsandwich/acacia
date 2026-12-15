#nullable enable

using Acacia.Engine.Behavior;
using Acacia.Engine.Gameplay;

namespace Acacia.Engine.Tests;

/// <summary>Declares the right leaf name with the wrong kind for contract-validation tests.</summary>
public sealed partial class WrongKindBrain : AgentBrain
{
    [Action("Work")]
    public void WorkAction()
    {
    }

    public static BehaviorGraphAsset BuildGraphRequiringTask()
    {
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(Bt.Task("Work"));
        return new BehaviorGraphAsset(builder.Build(), targetBrain: typeof(WrongKindBrain).FullName);
    }
}

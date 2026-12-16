#nullable enable

using Acacia.Engine.Behavior;
using Acacia.Engine.Gameplay;

namespace Acacia.Engine.Tests;

public sealed partial class PatrolBrain : AgentBrain
{
    public bool Tired;
    public bool Rested;
    public int PatrolTicks;
    public int RestTicks;

    [Condition]
    public bool IsTired() => Tired;

    [Condition]
    public bool IsRested() => Rested;

    [Action]
    public void Patrol() => PatrolTicks++;

    [Action]
    public void Rest() => RestTicks++;

    public static BehaviorGraphAsset BuildGraph()
    {
        var builder = new GraphBuilder();
        builder
            .Fsm("AI", initial: "Patrol", root: true)
            .State("Patrol", onUpdate: new[] { nameof(Patrol) })
            .State("Rest", onUpdate: new[] { nameof(Rest) })
            .Transition("Patrol", "Rest", condition: nameof(IsTired))
            .Transition("Rest", "Patrol", condition: nameof(IsRested));
        return new BehaviorGraphAsset(builder.Build(), targetBrain: typeof(PatrolBrain).FullName);
    }
}

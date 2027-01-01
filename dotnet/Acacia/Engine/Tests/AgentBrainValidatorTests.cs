#nullable enable

using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

public class AgentBrainValidatorTests
{
    [Fact]
    public void Brain_WithMissingLeaves_ThrowsContractException_NamingThem()
    {
        // PatrolBrain assigned EnemyBrain's graph: it lacks SeesTarget/IsDead/
        // AmmoAvailable/EnterCombat/ExitCombat/TickIdle/Attack.
        var brain = BrainTestHarness.CreateBrain<PatrolBrain>();
        var graph = EnemyBrain.BuildGraph();

        var ex = Assert.Throws<BehaviorContractException>(() => BrainTestHarness.BindAndValidate(brain, graph));
        Assert.Equal(typeof(PatrolBrain), ex.BrainType);
        Assert.Contains(new LeafRequirement("SeesTarget", LeafKind.Condition), ex.MissingLeaves);
        Assert.Contains(new LeafRequirement("Attack", LeafKind.Task), ex.MissingLeaves);
        Assert.Contains(nameof(EnemyBrain.Attack), ex.Message);
    }

    [Fact]
    public void Brain_WithMissingLeaves_RejectsManagedDriverConstruction()
    {
        Assert.Throws<BehaviorContractException>(() =>
            BrainTestHarness.Drive<PatrolBrain>(EnemyBrain.BuildGraph(), out _)
        );
    }

    [Fact]
    public void Brain_WithNoGraph_ThrowsClearError()
    {
        var brain = DetachedScripts.Create<DetachedBrain>();

        var ex = Assert.Throws<InvalidOperationException>(() => brain.EnsureInitialized());
        Assert.Contains("no behavior graph", ex.Message, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void Brain_DeltaTime_IsZeroOutsideATick()
    {
        var brain = DetachedScripts.Create<DetachedBrain>();
        float frame = Time.DeltaTime;
        Time.DeltaTime = 0.5f;
        try
        {
            Assert.Equal(0f, brain.LeafSeconds);
        }
        finally
        {
            Time.DeltaTime = frame;
        }
    }

    [Fact]
    public void Brain_Graph_IsHeldInTheScriptBlob()
    {
        var brain = DetachedScripts.Create<DetachedBrain>();
        var graph = AssetRef<BehaviorGraphAsset>.From(Guid.Parse("00000000-0000-0000-0000-0000000000b1"));

        brain.Graph = graph;

        Assert.Equal(graph, brain.Graph);
    }

    [Fact]
    public void Brain_BindsAnyTargetButItsOwner()
    {
        var brain = DetachedScripts.Create<DetachedBrain>();
        var target = new TaskTarget(1);

        brain.BindTarget(target, new Entity(0x0000_0001_0000_0002UL));
        brain.UnbindTarget(target);
        brain.UnbindTarget(target);

        var bound = Assert.Throws<ArgumentException>(() => brain.BindTarget(default, default));
        var unbound = Assert.Throws<ArgumentException>(() => brain.UnbindTarget(default));
        Assert.Equal("target", bound.ParamName);
        Assert.Equal("target", unbound.ParamName);
    }

    [Fact]
    public void Brain_SatisfyingContract_BindsAllRequiredLeaves()
    {
        var brain = BrainTestHarness.CreateBrain<EnemyBrain>();
        var asset = EnemyBrain.BuildGraph();

        var table = BrainTestHarness.BindAndValidate(brain, asset);

        foreach (var requirement in asset.RequiredLeaves)
        {
            Assert.True(table.Contains(requirement.Name, requirement.Kind));
        }
    }

    [Fact]
    public void Brain_WithRightNameWrongKind_ThrowsContractException()
    {
        var brain = BrainTestHarness.CreateBrain<WrongKindBrain>();
        var graph = WrongKindBrain.BuildGraphRequiringTask();

        var ex = Assert.Throws<BehaviorContractException>(() => BrainTestHarness.BindAndValidate(brain, graph));
        Assert.Contains(new LeafRequirement("Work", LeafKind.Task), ex.MissingLeaves);
        Assert.Contains("Task 'Work'", ex.Message);
    }
}

using Acacia.Engine.Behavior;
using Xunit;

namespace Acacia.Engine.Tests;

// End-to-end fixture for the LeafBindingGenerator. This is a plain partial class
// that does NOT derive from any ECS type: it relies solely on the generator
// adding the ILeafProvider implementation + LeafCatalog. The live generator runs
// against this test assembly (Acacia.SourceGenerator is referenced as an
// Analyzer), so the partial below is completed at compile time.
public partial class LeafBindingFixture
{
    public bool HungerChecks;
    public int TaskTicks;
    public bool ActionFired;

    public LayerStatus TaskResult = LayerStatus.Running;

    [Condition]
    public bool IsHungry()
    {
        HungerChecks = true;
        return true;
    }

    [Condition("custom_condition_name")]
    public bool RenamedCondition() => false;

    [Task(Category = "Combat", Tooltip = "Advance the attack")]
    public LayerStatus Attack()
    {
        TaskTicks++;
        return TaskResult;
    }

    [Action]
    public void Roar()
    {
        ActionFired = true;
    }
}

public class LeafBindingTests
{
    [Fact]
    public void Fixture_ImplementsILeafProvider()
    {
        var fixture = new LeafBindingFixture();
        Assert.IsAssignableFrom<ILeafProvider>(fixture);
    }

    [Fact]
    public void BindLeaves_RegistersConditionUnderMethodName()
    {
        var fixture = new LeafBindingFixture();
        var table = new LeafTable();
        ((ILeafProvider)fixture).BindLeaves(table);

        Assert.True(table.TryGetCondition("IsHungry", out var fn));
        Assert.True(fn());
        // Delegate is bound to the instance: invoking it mutates fixture state.
        Assert.True(fixture.HungerChecks);
    }

    [Fact]
    public void BindLeaves_RegistersTaskReturningLayerStatus()
    {
        var fixture = new LeafBindingFixture { TaskResult = LayerStatus.Success };
        var table = new LeafTable();
        ((ILeafProvider)fixture).BindLeaves(table);

        Assert.True(table.TryGetTask("Attack", out var fn));
        Assert.Equal(LayerStatus.Success, fn());
        Assert.Equal(1, fixture.TaskTicks);
    }

    [Fact]
    public void BindLeaves_RegistersActionAsVoidDelegate()
    {
        var fixture = new LeafBindingFixture();
        var table = new LeafTable();
        ((ILeafProvider)fixture).BindLeaves(table);

        Assert.True(table.TryGetAction("Roar", out var fn));
        fn();
        Assert.True(fixture.ActionFired);
    }

    [Fact]
    public void BindLeaves_HonorsNameOverride()
    {
        var fixture = new LeafBindingFixture();
        var table = new LeafTable();
        ((ILeafProvider)fixture).BindLeaves(table);

        Assert.True(table.HasCondition("custom_condition_name"));
        // The default method-name binding must NOT exist for the renamed leaf.
        Assert.False(table.HasCondition("RenamedCondition"));
    }

    [Fact]
    public void BindLeaves_BindsDistinctInstances()
    {
        var a = new LeafBindingFixture { TaskResult = LayerStatus.Success };
        var b = new LeafBindingFixture { TaskResult = LayerStatus.Failure };

        var tableA = new LeafTable();
        var tableB = new LeafTable();
        ((ILeafProvider)a).BindLeaves(tableA);
        ((ILeafProvider)b).BindLeaves(tableB);

        Assert.True(tableA.TryGetTask("Attack", out var fnA));
        Assert.True(tableB.TryGetTask("Attack", out var fnB));
        Assert.Equal(LayerStatus.Success, fnA());
        Assert.Equal(LayerStatus.Failure, fnB());
        Assert.Equal(1, a.TaskTicks);
        Assert.Equal(1, b.TaskTicks);
    }

    [Fact]
    public void LeafCatalog_ListsEveryLeafWithCorrectKind()
    {
        var catalog = LeafBindingFixture.LeafCatalog;
        Assert.Equal(4, catalog.Length);

        LeafCatalogEntry isHungry = Assert.Single(catalog, e => e.Name == "IsHungry");
        Assert.Equal(LeafKind.Condition, isHungry.Kind);
        Assert.Equal("bool IsHungry()", isHungry.Signature);

        LeafCatalogEntry renamed = Assert.Single(catalog, e => e.Name == "custom_condition_name");
        Assert.Equal(LeafKind.Condition, renamed.Kind);

        LeafCatalogEntry attack = Assert.Single(catalog, e => e.Name == "Attack");
        Assert.Equal(LeafKind.Task, attack.Kind);
        Assert.Equal("LayerStatus Attack()", attack.Signature);

        LeafCatalogEntry roar = Assert.Single(catalog, e => e.Name == "Roar");
        Assert.Equal(LeafKind.Action, roar.Kind);
        Assert.Equal("void Roar()", roar.Signature);
    }

    [Fact]
    public void LeafCatalog_CapturesCategoryAndTooltip()
    {
        LeafCatalogEntry attack = Assert.Single(LeafBindingFixture.LeafCatalog, e => e.Name == "Attack");
        Assert.Equal("Combat", attack.Category);
        Assert.Equal("Advance the attack", attack.Tooltip);

        LeafCatalogEntry isHungry = Assert.Single(LeafBindingFixture.LeafCatalog, e => e.Name == "IsHungry");
        Assert.Null(isHungry.Category);
        Assert.Null(isHungry.Tooltip);
    }
}

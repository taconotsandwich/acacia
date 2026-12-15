using Acacia.Engine.Behavior;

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

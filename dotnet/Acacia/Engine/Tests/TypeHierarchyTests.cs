using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;

// W7: top-level (non-`file`-scoped) so the BehaviourRegistrationGenerator
// can reference it from the generated `ScriptSerializer.g.cs`. Renamed
// to avoid colliding with other test fixtures' AcaciaScript types.
internal sealed partial class TypeHierarchyTestBehaviour : AcaciaScript, IUpdate
{
    public void Update() { }
}

public class TypeHierarchyTests
{
    [Fact]
    public void AcaciaScript_Is_Component()
    {
        AcaciaScript b = new TypeHierarchyTestBehaviour();
        Assert.IsAssignableFrom<Component>(b);
    }

    [Fact]
    public void AcaciaScript_Enabled_Defaults_True()
    {
        var script = new TypeHierarchyTestBehaviour();
        Assert.True(script.Enabled);
    }
}

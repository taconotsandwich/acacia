using Acacia.Engine;
using Acacia.Engine.UI;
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

    [Fact]
    public void UICanvas_Is_General_Component()
    {
        var canvas = new UICanvas(new EntityRef(new Entity { Bits = 0x0000000100000001UL }));

        Assert.IsAssignableFrom<Component>(canvas);
        Assert.IsNotAssignableFrom<IComponent3D>(canvas);
        Assert.IsNotAssignableFrom<IComponent2D>(canvas);
    }
}

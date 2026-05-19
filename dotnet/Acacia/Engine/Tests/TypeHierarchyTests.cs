using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;

file sealed class TestBehaviour : AcaciaScript, IUpdate
{
    public void Update() { }
}

public class TypeHierarchyTests
{
    [Fact]
    public void AcaciaScript_Is_Component()
    {
        AcaciaScript b = new TestBehaviour();
        Assert.IsAssignableFrom<Component>(b);
    }

    [Fact]
    public void AcaciaScript_Enabled_Defaults_True()
    {
        var script = new TestBehaviour();
        Assert.True(script.Enabled);
    }
}

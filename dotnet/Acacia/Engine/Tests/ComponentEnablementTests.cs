using Acacia.Engine.Audio;
using Acacia.Engine.Cameras2D;
using Acacia.Engine.Cameras3D;
using Acacia.Engine.Physics2D;
using Acacia.Engine.Physics3D;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Zones;
using Xunit;

namespace Acacia.Engine.Tests;

public class ComponentEnablementTests
{
    [Fact]
    public void UserScriptInheritsWorkingEnablementWithoutImplementingIt()
    {
        var script = new EnablementUserScript();
        IEnableableComponent toggle = script;
        Assert.True(script.Enabled);
        toggle.Enabled = false;
        Assert.False(script.Enabled);
        script.Enabled = true;
        Assert.True(toggle.Enabled);
    }

    [Theory]
    [InlineData(typeof(Component))]
    [InlineData(typeof(Component2D))]
    [InlineData(typeof(Component3D))]
    [InlineData(typeof(Transform2D))]
    [InlineData(typeof(Transform3D))]
    [InlineData(typeof(MeshFilter))]
    public void DataComponentsExposeNoEnablement(Type type)
    {
        Assert.False(typeof(IEnableableComponent).IsAssignableFrom(type));
        Assert.Null(type.GetProperty(nameof(IEnableableComponent.Enabled)));
    }

    [Theory]
    [InlineData(typeof(AcaciaScript))]
    [InlineData(typeof(Camera2D))]
    [InlineData(typeof(Camera3D))]
    [InlineData(typeof(Renderer))]
    [InlineData(typeof(Collider2D))]
    [InlineData(typeof(Collider3D))]
    [InlineData(typeof(AudioSource2D))]
    [InlineData(typeof(AudioSource3D))]
    [InlineData(typeof(Zone2D))]
    [InlineData(typeof(Zone3D))]
    [InlineData(typeof(global::Acacia.Engine.Terrain3D.Terrain3D))]
    [InlineData(typeof(global::Acacia.Engine.Terrain3D.TerrainStreamingSource))]
    public void ToggleableComponentsExposeTheEngineCapability(Type type)
    {
        Assert.True(typeof(IEnableableComponent).IsAssignableFrom(type));
        var enabled = type.GetProperty(nameof(IEnableableComponent.Enabled));
        Assert.NotNull(enabled);
        Assert.True(enabled.CanRead);
        Assert.True(enabled.CanWrite);
    }
}

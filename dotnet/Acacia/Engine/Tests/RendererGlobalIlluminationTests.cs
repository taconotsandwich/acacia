using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class RendererGlobalIlluminationTests
{
    [Fact]
    public void InvalidGiValuesFailBeforeNativeCalls()
    {
        var entity = new EntityRef(new Entity { Bits = 1 });
        var mesh = new MeshRenderer(entity);
        var skinned = new SkinnedMeshRenderer(entity);
        Assert.Throws<ArgumentOutOfRangeException>(() => mesh.GlobalIllumination = (GlobalIllumination)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => skinned.GlobalIllumination = (GlobalIllumination)255);
        foreach (float value in new[] { 0f, -1f, float.NaN, float.PositiveInfinity })
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => mesh.LightmapScale = value);
            Assert.Throws<ArgumentOutOfRangeException>(() => skinned.LightmapScale = value);
        }
    }
}

using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class RendererGlobalIlluminationTests
{
    [Fact]
    public void BakeLayoutPropertiesAreReadOnly()
    {
        foreach (Type rendererType in new[] { typeof(MeshRenderer), typeof(SkinnedMeshRenderer) })
        {
            var gi = rendererType.GetProperty(nameof(MeshRenderer.GlobalIllumination))!;
            var scale = rendererType.GetProperty(nameof(MeshRenderer.LightmapScale))!;
            Assert.True(gi.CanRead, $"{rendererType.Name}.GlobalIllumination must be readable");
            Assert.Null(gi.SetMethod);
            Assert.True(scale.CanRead, $"{rendererType.Name}.LightmapScale must be readable");
            Assert.Null(scale.SetMethod);
        }
    }
}

using Acacia.Engine.Cameras3D;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class EnvironmentEffectsTests
{
    [Fact]
    public void CameraEffectsRejectUnknownBitsBeforeNativeAccess()
    {
        var camera = new Camera3D(new EntityRef(new Entity { Bits = 1 }));
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.EnvironmentEffects = (EnvironmentEffects)16);
        Assert.Throws<ArgumentOutOfRangeException>(() => camera.EnvironmentEffects = (EnvironmentEffects)255);
    }
}

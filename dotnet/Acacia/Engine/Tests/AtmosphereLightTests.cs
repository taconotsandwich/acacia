using Acacia.Engine.Lighting3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class AtmosphereLightTests
{
    [Fact]
    public void DirectionalRoleRejectsUndefinedValuesBeforeNativeCalls()
    {
        var light = new DirectionalLight3D(new EntityRef(new Entity { Bits = 1 }));
        Assert.Throws<ArgumentOutOfRangeException>(() => light.AtmosphereLight = (AtmosphereLight)255);
    }
}

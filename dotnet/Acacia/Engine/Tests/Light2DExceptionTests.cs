using Acacia.Engine.Lighting2D;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class Light2DExceptionTests
{
    [Fact]
    public void AFailureThatRefusedNoValueIsAPlainInvalidOperation()
    {
        if (!NativeFfiFixture.IsAvailable("2D light errors", "acacia_light2d_last_error"))
            return;
        Light2DException.ThrowIfFailed(StatusCode.Ok, "set");
        // Assert.Throws takes no derived type, so a Light2DException fails it.
        Assert.Throws<InvalidOperationException>(() =>
            Light2DException.ThrowIfFailed(StatusCode.ComponentNotFound, "set")
        );
    }
}

namespace Acacia.Engine.Tests;

public sealed class ThrowingEventHandler : AcaciaScript, IHandle<TestEvent>
{
    public void Handle(TestEvent e) => throw new InvalidOperationException(e.Value.ToString());
}

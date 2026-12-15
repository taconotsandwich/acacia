namespace Acacia.Engine.Tests;

public sealed class TestEventHandler : AcaciaScript, IHandle<TestEvent>
{
    public int Count { get; private set; }
    public int LastValue { get; private set; }
    public bool SawCurrent { get; private set; }

    public void Handle(TestEvent e)
    {
        Count++;
        LastValue = e.Value;
        SawCurrent = ReferenceEquals(AcaciaScript.Current, this);
    }
}

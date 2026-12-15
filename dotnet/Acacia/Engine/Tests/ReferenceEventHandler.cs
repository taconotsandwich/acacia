namespace Acacia.Engine.Tests;

public sealed class ReferenceEventHandler : AcaciaScript, IHandle<ReferenceEvent>
{
    public int Count { get; private set; }

    public ReferenceEvent? LastEvent { get; private set; }

    public void Handle(ReferenceEvent e)
    {
        Count++;
        LastEvent = e;
    }
}

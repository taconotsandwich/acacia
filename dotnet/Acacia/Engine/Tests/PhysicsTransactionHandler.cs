using Acacia.Engine.Physics3D;

namespace Acacia.Engine.Tests;

internal sealed partial class PhysicsTransactionHandler
    : AcaciaScript,
        IHandle<CollisionEvent3D>,
        IHandle<TriggerEvent3D>
{
    private readonly Action _execute = static () => { };

    internal PhysicsTransactionHandler() { }

    internal PhysicsTransactionHandler(Action execute)
    {
        _execute = execute;
    }

    internal int CollisionCount { get; private set; }

    internal int TriggerCount { get; private set; }

    internal bool SawCurrent { get; private set; }

    public void Handle(CollisionEvent3D value)
    {
        CollisionCount++;
        SawCurrent |= ReferenceEquals(AcaciaScript.Current, this);
        _execute();
    }

    public void Handle(TriggerEvent3D value)
    {
        TriggerCount++;
        SawCurrent |= ReferenceEquals(AcaciaScript.Current, this);
        _execute();
    }
}

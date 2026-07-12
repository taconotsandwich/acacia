using Acacia.Engine;

namespace ScriptTestAssembly;

[Serializable]
public sealed class LifecycleReference
{
    internal static readonly ulong Generation = BitConverter.ToUInt64(Guid.NewGuid().ToByteArray());

    public int Value;

    [Reference]
    public LifecycleReference? Next;

    [Reference]
    public LifecycleReference? Shared;
}

public partial class ReferenceLifecycleScript : AcaciaScript, IAwake
{
    [Reference]
    public LifecycleReference? Root;

    public int Observation;
    public int AwakeCount;
    public ulong ReferenceGeneration;

    public void Awake()
    {
        AwakeCount++;
        LifecycleReference? firstRoot = Root;
        LifecycleReference? secondRoot = Root;
        LifecycleReference? next = firstRoot?.Next;

        int observation = 0;
        if (firstRoot is not null)
            observation |= 1 << 0;
        if (ReferenceEquals(firstRoot, secondRoot))
            observation |= 1 << 1;
        if (next is not null)
            observation |= 1 << 2;
        if (ReferenceEquals(next?.Next, firstRoot))
            observation |= 1 << 3;
        if (ReferenceEquals(firstRoot?.Shared, next))
            observation |= 1 << 4;
        if (firstRoot?.Value == 11 && next?.Value == 22)
            observation |= 1 << 5;

        Observation = observation;
        ReferenceGeneration = LifecycleReference.Generation;
    }
}

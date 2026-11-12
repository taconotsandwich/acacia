using Acacia.Engine;

namespace ScriptTestAssembly;

/// <summary>An element an effect applies, closing <see cref="IEffect{TElement}"/>.</summary>
public sealed class Fire
{
}

public interface IEffect<TElement>
{
}

/// <summary>A generic implementation: <c>IEffect&lt;Fire&gt;</c> closes it as <c>Burn&lt;Fire&gt;</c>.</summary>
[Serializable]
public sealed class Burn<T> : IEffect<T>
{
    public int Stacks;
}

/// <summary>
/// Holds a generic implementation in a <c>[Reference]</c> field. The first Awake stores a
/// <c>Burn&lt;Fire&gt;</c>; every Awake reports the stacks it reads back.
/// </summary>
public partial class GenericReferenceScript : AcaciaScript, IAwake
{
    public const int StoredStacks = 3;

    [Reference]
    public IEffect<Fire>? Effect;

    public int ObservedStacks;
    public int AwakeCount;

    public void Awake()
    {
        AwakeCount++;
        if (AwakeCount == 1)
            Effect = new Burn<Fire> { Stacks = StoredStacks };
        ObservedStacks = Effect is Burn<Fire> burn ? burn.Stacks : -1;
    }
}

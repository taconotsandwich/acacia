using Acacia.Engine;

namespace ScriptTestAssembly;

/// <summary>Reads the reference it holds and stores another one at every update.</summary>
public partial class ReferenceWriter : AcaciaScript, IUpdate
{
    [Reference]
    public IEffect<Fire>? Effect;

    public int Observed;

    public void Update()
    {
        Observed = Effect is Burn<Fire> burn ? burn.Stacks : 0;
        Effect = new Burn<Fire> { Stacks = Observed + 1 };
    }
}

public interface IAura
{
}

[Serializable]
public sealed class Glow : IAura
{
    public int Strength;
#if GLOW_LAYOUT_CHANGED
    public int Radius = 2;
#endif
}

#if !AURA_SCRIPT_REMOVED
/// <summary>
/// The only script with a field for <see cref="IAura"/>, so <c>AURA_SCRIPT_REMOVED</c> takes that
/// contract out of the script metadata with it.
/// </summary>
public partial class AuraScript : AcaciaScript, IAwake
{
    public const int StoredStrength = 4;

    [Reference]
    public IAura? Aura;

    public int ObservedStrength;

    public void Awake()
    {
        ObservedStrength = Aura is Glow glow ? glow.Strength : 0;
        Aura ??= new Glow { Strength = StoredStrength };
    }
}
#endif

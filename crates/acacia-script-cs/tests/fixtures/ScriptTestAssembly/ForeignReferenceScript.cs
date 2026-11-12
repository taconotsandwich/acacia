using Acacia.Engine;
using ScriptPackageAssembly;

namespace ScriptTestAssembly;

/// <summary>
/// Holds an implementation declared in ScriptPackageAssembly in a <c>[Reference]</c> list. The
/// first Awake stores one; every Awake reports what it reads back, and every Update raises the
/// stored ability's power.
/// </summary>
public partial class ForeignReferenceScript : AcaciaScript, IAwake, IUpdate
{
    public const int StoredPower = 7;
    public const int PowerStep = 2;

    [Reference]
    public List<IForeignAbility>? Abilities;

    public int Observation;
    public int ObservedPower;
    public int AwakeCount;

    public void Awake()
    {
        AwakeCount++;
        if (AwakeCount == 1)
            Abilities = new List<IForeignAbility> { new ForeignAbility { Power = StoredPower, Charge = 3 } };

        IForeignAbility first = Abilities![0];
        IForeignAbility again = Abilities[0];
        int observation = 0;
        if (Abilities.Count == 1)
            observation |= 1 << 0;
        if (first is ForeignAbility)
            observation |= 1 << 1;
        if (ReferenceEquals(first, again))
            observation |= 1 << 2;
        Observation = observation;
        ObservedPower = first.Strength();
    }

    public void Update() => ((ForeignAbility)Abilities![0]).Power += PowerStep;
}

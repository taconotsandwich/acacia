namespace ScriptPackageAssembly;

/// <summary>A reference role a consumer assembly stores implementations of.</summary>
public interface IForeignAbility
{
    int Strength();
}

/// <summary>
/// An implementation the package does not store itself, so the package never weaves it: a
/// consumer stores it through its public fields only.
/// </summary>
[Serializable]
public sealed class ForeignAbility : IForeignAbility
{
    public int Power;

    public int Bonus;

    public System.Numerics.Vector3 Offset;

    private int _charge;

    public int Charge
    {
        get => _charge;
        set => _charge = value;
    }

    public int Strength() => Power;
}

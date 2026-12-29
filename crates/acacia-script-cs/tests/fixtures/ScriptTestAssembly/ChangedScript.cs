#if !CHANGED_SCRIPT_REMOVED
using Acacia.Engine;

namespace ScriptTestAssembly;

/// <summary>
/// A script whose type the reload tests edit. <c>CHANGED_SCRIPT_REMOVED</c> leaves it out of the
/// assembly, <c>CHANGED_SCRIPT_FIELDS</c> gives it <c>Armor</c> in place of <c>Speed</c>, and
/// <c>CHANGED_SCRIPT_TYPES</c> retypes <c>Health</c>, <c>Label</c> and <c>Nearest</c>. The first
/// Awake changes fields of each kind, so a value the tests find after a reload is one from play.
/// No scene can hold the infinite one.
/// </summary>
public partial class ChangedScript : AcaciaScript, IAwake
{
#if CHANGED_SCRIPT_TYPES
    public double Health = 5.0;
    public int Label = 99;
    public int Nearest = 77;
    public int AwakeCount;
    public int Armor = 12;

    public void Awake()
    {
        AwakeCount++;
    }
#else
    public int Health = 5;
    public string Label = "declared";
    public float Nearest = 100f;
    public int AwakeCount;
#if CHANGED_SCRIPT_FIELDS
    public int Armor = 12;
#else
    public float Speed = 1.25f;
#endif

    public void Awake()
    {
        AwakeCount++;
        if (AwakeCount != 1)
            return;
        Health *= 2;
        Label += ", played";
        Nearest = float.PositiveInfinity;
    }
#endif
}
#endif

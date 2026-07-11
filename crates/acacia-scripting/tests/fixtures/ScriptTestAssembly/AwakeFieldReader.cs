using Acacia.Engine;

namespace ScriptTestAssembly;

public partial class AwakeFieldReader : AcaciaScript, IAwake
{
    public float Speed = 2.5f;
    public string Label = "awake-default";

    internal static float ObservedSpeed { get; private set; }
    internal static string? ObservedLabel { get; private set; }

    public void Awake()
    {
        ObservedSpeed = Speed;
        ObservedLabel = Label;
    }

    internal static void ResetObservations()
    {
        ObservedSpeed = float.NaN;
        ObservedLabel = null;
    }
}

using System.Numerics;
using Acacia.Engine;

namespace ScriptTestAssembly;

public partial class RmwFieldScript : AcaciaScript, IStart, IUpdate
{
    public Vector3 Position = new(1f, 2f, 3f);
    public int[] Counters = [10, 20];

    internal static Vector3 ObservedPosition { get; private set; }
    internal static int ObservedCounter { get; private set; }
    internal static int IndexEvaluations { get; private set; }
    internal static bool ThrowWasCaught { get; private set; }

    public void Start()
    {
        Position.X += ReentrantDelta();
        Counters[NextIndex()]++;
        try
        {
            Position.Z += ThrowingDelta();
        }
        catch (InvalidOperationException)
        {
            ThrowWasCaught = true;
        }
    }

    public void Update()
    {
        ObservedPosition = Position;
        ObservedCounter = Counters[0];
    }

    private float ReentrantDelta()
    {
        Position.Y = 40f;
        return 5f;
    }

    private static int NextIndex()
    {
        IndexEvaluations++;
        return 0;
    }

    private static float ThrowingDelta()
    {
        throw new InvalidOperationException("expected RMW test exception");
    }

    internal static void ResetObservations()
    {
        ObservedPosition = default;
        ObservedCounter = 0;
        IndexEvaluations = 0;
        ThrowWasCaught = false;
    }
}

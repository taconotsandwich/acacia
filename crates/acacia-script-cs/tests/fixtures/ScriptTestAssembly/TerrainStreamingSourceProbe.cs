using Acacia.Engine;
using Acacia.Engine.Terrain3D;

namespace ScriptTestAssembly;

/// <summary>
/// Gets the node's native TerrainStreamingSource on Start and turns it off,
/// so a test can check that the toggle reached the Rust enable bit.
/// </summary>
public class TerrainStreamingSourceProbe : AcaciaScript, IStart
{
    public const int Found = 1;
    public const int SameAsOf = 2;
    public const int Toggled = 4;
    public const int Threw = 8;

    public static int Flags;
    /// <summary>Enabled before the write, then Enabled read back after it.</summary>
    public static float[] Values = new float[2];
    public static string Error = "";

    public static void Reset()
    {
        Flags = 0;
        Values = new float[2];
        Error = "";
    }

    public void Start()
    {
        Reset();
        try
        {
            if (!Node.TryGet<TerrainStreamingSource>(out var source) || source is null)
                return;
            Flags |= Found;
            if (ReferenceEquals(source, TerrainStreamingSource.Of(Entity)))
                Flags |= SameAsOf;

            Values[0] = source.Enabled ? 1.0f : 0.0f;
            source.Enabled = false;
            Values[1] = source.Enabled ? 1.0f : 0.0f;
            Flags |= Toggled;
        }
        catch (Exception e)
        {
            Flags |= Threw;
            Error = $"{e.GetType().Name}: {e.Message}";
        }
    }
}

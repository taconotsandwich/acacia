using System.Numerics;
using Acacia.Engine;
using TerrainComponent = Acacia.Engine.Terrain3D.Terrain3D;

namespace ScriptTestAssembly;

/// <summary>
/// Gets the node's native Terrain3D on Start and records what a script
/// reads from it: the component itself, a height and a normal sample at
/// <see cref="Probe"/>, and the configuration the wrapper reports.
/// </summary>
public class TerrainProbe : AcaciaScript, IStart
{
    public const int Found = 1;
    public const int SameAsOf = 2;
    public const int Sampled = 4;
    public const int ReadConfig = 8;
    public const int Threw = 16;

    public static readonly Vector3 Probe = new(2.0f, 0.0f, 1.0f);

    public static int Flags;
    public static float[] Values = new float[11];
    public static string Error = "";

    public static void Reset()
    {
        Flags = 0;
        Values = new float[11];
        Error = "";
    }

    public void Start()
    {
        Reset();
        try
        {
            if (!Node.TryGet<TerrainComponent>(out var terrain) || terrain is null)
                return;
            Flags |= Found;
            if (ReferenceEquals(terrain, TerrainComponent.Of(Entity)))
                Flags |= SameAsOf;

            float height = terrain.SampleHeight(Probe);
            Vector3 normal = terrain.SampleNormal(Probe);
            Values[0] = height;
            Values[1] = normal.X;
            Values[2] = normal.Y;
            Values[3] = normal.Z;
            Flags |= Sampled;

            Values[4] = terrain.GridWidth;
            Values[5] = terrain.GridHeight;
            Values[6] = terrain.TileWorldSize;
            Values[7] = terrain.MinHeight;
            Values[8] = terrain.MaxHeight;
            Values[9] = terrain.HeightmapResolution;
            Values[10] = terrain.LayerCount;
            Flags |= ReadConfig;
        }
        catch (Exception e)
        {
            Flags |= Threw;
            Error = $"{e.GetType().Name}: {e.Message}";
        }
    }
}

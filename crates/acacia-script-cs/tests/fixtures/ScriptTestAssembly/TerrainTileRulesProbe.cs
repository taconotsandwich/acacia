using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.Terrain3D;
using TerrainComponent = Acacia.Engine.Terrain3D.Terrain3D;

namespace ScriptTestAssembly;

/// <summary>
/// Exercises Terrain3D.CreateTile and Terrain3D.UpdateTile rules against
/// asset-listed and unlisted cells from C#.
/// </summary>
public class TerrainTileRulesProbe : AcaciaScript, IStart
{
    public const int ListedCreateRefused = 1;
    public const int UnlistedCreateOk = 2;
    public const int ListedUpdateOk = 4;
    public const int Threw = 8;

    public static int Flags;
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
            if (!Node.TryGet<TerrainComponent>(out var terrain) || terrain is null)
                return;

            int resolution = terrain.HeightmapResolution;
            float[] heights = new float[resolution * resolution];
            Array.Fill(heights, 25.0f);
            var content = new TerrainTileContent { Heights = heights };

            try
            {
                terrain.CreateTile(0, 0, in content);
            }
            catch (InvalidOperationException)
            {
                Flags |= ListedCreateRefused;
            }

            terrain.CreateTile(1, 0, in content);
            Values[0] = terrain.SampleHeight(new Vector3(6.0f, 0.0f, 2.0f));
            Flags |= UnlistedCreateOk;

            float[] updated = new float[resolution * resolution];
            Array.Fill(updated, 42.0f);
            var updateContent = new TerrainTileContent { Heights = updated };
            terrain.UpdateTile(0, 0, in updateContent);
            Values[1] = terrain.SampleHeight(new Vector3(2.0f, 0.0f, 2.0f));
            Flags |= ListedUpdateOk;
        }
        catch (Exception e)
        {
            Flags |= Threw;
            Error = $"{e.GetType().Name}: {e.Message}";
        }
    }
}

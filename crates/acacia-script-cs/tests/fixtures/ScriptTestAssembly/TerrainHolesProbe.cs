using Acacia.Engine;
using Acacia.Engine.Terrain3D;
using TerrainComponent = Acacia.Engine.Terrain3D.Terrain3D;

namespace ScriptTestAssembly;

/// <summary>
/// Writes tiles with hole flags through Terrain3D.CreateTile and
/// Terrain3D.UpdateTile, for the host to compare with each tile's hole mask.
/// </summary>
public class TerrainHolesProbe : AcaciaScript, IStart
{
    public const int PatternCreated = 1;
    public const int AllHolesCreated = 2;
    public const int HolesCleared = 4;
    public const int PatternUpdated = 8;
    public const int Threw = 16;

    public static int Flags;
    public static float[] Values = new float[1];
    public static string Error = "";

    public static void Reset()
    {
        Flags = 0;
        Values = new float[1];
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
            int texels = resolution * resolution;
            float[] heights = new float[texels];
            Array.Fill(heights, 25.0f);

            bool[] pattern = new bool[texels];
            for (int index = 0; index < texels; index++)
                pattern[index] = index % 5 < 2;
            bool[] allHoles = new bool[texels];
            Array.Fill(allHoles, true);
            bool[] noHoles = new bool[texels];

            terrain.CreateTile(0, 0, new TerrainTileContent { Heights = heights, Holes = pattern });
            Flags |= PatternCreated;

            terrain.CreateTile(1, 0, new TerrainTileContent { Heights = heights, Holes = allHoles });
            Flags |= AllHolesCreated;

            terrain.CreateTile(2, 0, new TerrainTileContent { Heights = heights, Holes = allHoles });
            terrain.UpdateTile(2, 0, new TerrainTileContent { Heights = heights, Holes = noHoles });
            Flags |= HolesCleared;

            terrain.CreateTile(3, 0, new TerrainTileContent { Heights = heights });
            terrain.UpdateTile(3, 0, new TerrainTileContent { Heights = heights, Holes = pattern });
            Flags |= PatternUpdated;
        }
        catch (Exception e)
        {
            Flags |= Threw;
            Error = $"{e.GetType().Name}: {e.Message}";
        }
    }
}

using Acacia.Engine;
using Acacia.Engine.Terrain3D;
using TerrainComponent = Acacia.Engine.Terrain3D.Terrain3D;

namespace ScriptTestAssembly;

/// <summary>
/// Reads the node's Terrain3D render, collision and streaming settings on
/// Start, writes <see cref="Written"/> back, and reads them again, so a test
/// can compare every step against the native component.
/// </summary>
public class TerrainSettingsProbe : AcaciaScript, IStart
{
    public const int Read = 1;
    public const int Wrote = 2;
    public const int ReadBack = 4;
    public const int Threw = 8;

    public const int SettingCount = 8;

    internal static readonly StreamingConfig WrittenStreaming = new()
    {
        LoadDistance = 500.0f,
        HysteresisMargin = 16.0f,
        MemoryBudgetMb = 256,
        MaxConcurrentLoads = 1,
        MipStreaming = true,
    };

    public static int Flags;
    public static float[] Values = new float[2 * SettingCount];
    public static string Error = "";

    public static void Reset()
    {
        Flags = 0;
        Values = new float[2 * SettingCount];
        Error = "";
    }

    public void Start()
    {
        Reset();
        try
        {
            var terrain = TerrainComponent.Of(Entity);
            Record(terrain, 0);
            Flags |= Read;

            terrain.ClipmapLevels = 3;
            terrain.ClipmapBaseResolution = 48;
            terrain.CollisionResolution = 16;
            terrain.StreamingConfig = WrittenStreaming;
            Flags |= Wrote;

            Record(terrain, SettingCount);
            Flags |= ReadBack;
        }
        catch (Exception e)
        {
            Flags |= Threw;
            Error = $"{e.GetType().Name}: {e.Message}";
        }
    }

    private static void Record(TerrainComponent terrain, int offset)
    {
        StreamingConfig streaming = terrain.StreamingConfig;
        Values[offset] = terrain.ClipmapLevels;
        Values[offset + 1] = terrain.ClipmapBaseResolution;
        Values[offset + 2] = terrain.CollisionResolution;
        Values[offset + 3] = streaming.LoadDistance;
        Values[offset + 4] = streaming.HysteresisMargin;
        Values[offset + 5] = streaming.MemoryBudgetMb;
        Values[offset + 6] = streaming.MaxConcurrentLoads;
        Values[offset + 7] = streaming.MipStreaming ? 1.0f : 0.0f;
    }
}

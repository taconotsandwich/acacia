using Acacia.Engine;
using TerrainComponent = Acacia.Engine.Terrain3D.Terrain3D;

namespace ScriptTestAssembly;

/// <summary>
/// Reads the node's Terrain3D collider material and collision groups on
/// Start, so a test can compare them with the loaded TerrainData asset.
/// </summary>
public class TerrainPhysicsProbe : AcaciaScript, IStart
{
    public const int Read = 1;
    public const int Threw = 2;

    public static int Flags;
    public static float[] Values = new float[4];
    public static string Error = "";

    public static void Reset()
    {
        Flags = 0;
        Values = new float[4];
        Error = "";
    }

    public void Start()
    {
        Reset();
        try
        {
            var terrain = TerrainComponent.Of(Entity);
            Values[0] = terrain.Friction;
            Values[1] = terrain.Restitution;
            Values[2] = terrain.CollisionGroupMembership;
            Values[3] = terrain.CollisionGroupFilter;
            Flags |= Read;
        }
        catch (Exception e)
        {
            Flags |= Threw;
            Error = $"{e.GetType().Name}: {e.Message}";
        }
    }
}

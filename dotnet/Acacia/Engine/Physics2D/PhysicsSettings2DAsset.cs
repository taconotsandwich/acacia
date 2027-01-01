using System.Numerics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Physics2D;

/// <summary>Project-wide 2D physics configuration: gravity, stepping, and solver iterations.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("physics2d")]
[AssetCatalogType("acacia.physics2d.physicssettings2d")]
public class PhysicsSettings2DAsset : AcaciaDataAsset
{
    /// <summary>Global 2D gravity vector applied to all dynamic rigid bodies.</summary>
    public Vector2 Gravity = new(0f, -9.81f);

    /// <summary>Fixed timestep in seconds for each 2D physics simulation step.</summary>
    public float FixedTimestep = 1f / 60f;

    /// <summary>What steps the 2D physics simulation.</summary>
    public SimulationMode2D SimulationMode = SimulationMode2D.FixedUpdate;

    /// <summary>Number of velocity solver iterations per step.</summary>
    public int VelocityIterations = 4;

    /// <summary>Number of position solver iterations per step.</summary>
    public int PositionIterations = 1;
}

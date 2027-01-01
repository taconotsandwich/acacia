using System.Numerics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Physics3D;

/// <summary>Project-wide 3D physics configuration: gravity, stepping, solver iterations, and sleeping.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("physics3d")]
[AssetCatalogType("acacia.physics3d.physicssettings3d")]
public sealed class PhysicsSettings3DAsset : AcaciaDataAsset
{
    /// <summary>Global gravity vector applied to all dynamic rigid bodies.</summary>
    public Vector3 Gravity = new(0f, -9.81f, 0f);

    /// <summary>Fixed timestep in seconds for each physics simulation step.</summary>
    public float FixedTimestep = 1f / 60f;

    /// <summary>Number of velocity solver iterations per step.</summary>
    public int VelocityIterations = 4;

    /// <summary>Number of position solver iterations per step.</summary>
    public int PositionIterations = 1;

    /// <summary>Maximum linear velocity of a rigid body.</summary>
    public float MaxVelocity = 100f;

    /// <summary>Linear velocity threshold below which a body may be put to sleep.</summary>
    public float LinearSleepThreshold = 0.01f;

    /// <summary>Angular velocity threshold, in radians per second, below which a body may be put to sleep.</summary>
    public float AngularSleepThreshold = 0.01f;

    /// <summary>Time in seconds a body must remain below the velocity thresholds before sleeping.</summary>
    public float SleepTimeThreshold = 2f;

    /// <summary>Whether continuous collision detection is enabled to prevent tunneling.</summary>
    public bool CcdEnabled = true;

    /// <summary>Whether physics queries include trigger colliders when using the global trigger policy.</summary>
    public bool QueriesHitTriggers = true;
}

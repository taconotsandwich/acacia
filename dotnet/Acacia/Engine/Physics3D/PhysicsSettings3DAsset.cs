using System.Numerics;
using Acacia.Engine.Physics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Physics3D;

/// <summary>Project-wide 3D physics configuration such as gravity, solver iterations, and material defaults.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("physics3d")]
public class PhysicsSettings3DAsset : AcaciaDataAsset
{
    /// <summary>Global gravity vector applied to all dynamic rigid bodies.</summary>
    public Vector3 Gravity = new(0f, -9.81f, 0f);

    /// <summary>Fixed timestep in seconds for each physics simulation step.</summary>
    public float FixedTimestep = 0.016666f;

    /// <summary>Number of velocity solver iterations per step.</summary>
    public int VelocityIterations = 4;

    /// <summary>Number of position stabilization iterations per step.</summary>
    public int StabilizationIterations = 1;

    /// <summary>Whether continuous collision detection is enabled to prevent tunneling.</summary>
    public bool CcdEnabled = true;

    /// <summary>Whether physics queries include trigger colliders when using the global trigger policy.</summary>
    public bool QueriesHitTriggers = true;

    /// <summary>Linear velocity threshold below which a body may be put to sleep.</summary>
    public float SleepLinearThreshold = 0.1f;

    /// <summary>Angular velocity threshold below which a body may be put to sleep.</summary>
    public float SleepAngularThreshold = 0.1f;

    /// <summary>Time in seconds a body must remain below thresholds before sleeping.</summary>
    public float SleepTimeThreshold = 2.0f;

    /// <summary>Default friction coefficient for new physics materials.</summary>
    public float DefaultFriction = 0.5f;

    /// <summary>Default restitution (bounciness) for new physics materials.</summary>
    public float DefaultRestitution = 0.0f;

    /// <summary>Combine rule for friction when two materials collide.</summary>
    public CombineMode FrictionCombine = CombineMode.Average;

    /// <summary>Combine rule for restitution when two materials collide.</summary>
    public CombineMode RestitutionCombine = CombineMode.Average;
}

using System.Numerics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public enum CombineMode3D : byte
{
    Average = 0,
    Minimum = 1,
    Maximum = 2,
    Multiply = 3,
}

/// <summary>Project-wide 3D physics configuration such as gravity, solver iterations, and material defaults.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("physics")]
public class PhysicsSettings3D : AcaciaData
{
    /// <summary>Global gravity vector applied to all dynamic rigid bodies.</summary>
    public Vector3 gravity = new(0f, -9.81f, 0f);

    /// <summary>Fixed timestep in seconds for each physics simulation step.</summary>
    public float fixed_timestep = 0.016666f;

    /// <summary>Number of velocity solver iterations per step.</summary>
    public int velocity_iterations = 4;

    /// <summary>Number of position stabilization iterations per step.</summary>
    public int stabilization_iterations = 1;

    /// <summary>Whether continuous collision detection is enabled to prevent tunneling.</summary>
    public bool ccd_enabled = true;

    /// <summary>Whether physics queries include trigger colliders when using the global trigger policy.</summary>
    public bool queries_hit_triggers = true;

    /// <summary>Linear velocity threshold below which a body may be put to sleep.</summary>
    public float sleep_linear_threshold = 0.1f;

    /// <summary>Angular velocity threshold below which a body may be put to sleep.</summary>
    public float sleep_angular_threshold = 0.1f;

    /// <summary>Time in seconds a body must remain below thresholds before sleeping.</summary>
    public float sleep_time_threshold = 2.0f;

    /// <summary>Default friction coefficient for new physics materials.</summary>
    public float default_friction = 0.5f;

    /// <summary>Default restitution (bounciness) for new physics materials.</summary>
    public float default_restitution = 0.0f;

    /// <summary>Combine rule for friction when two materials collide.</summary>
    public CombineMode3D friction_combine = CombineMode3D.Average;

    /// <summary>Combine rule for restitution when two materials collide.</summary>
    public CombineMode3D restitution_combine = CombineMode3D.Average;
}

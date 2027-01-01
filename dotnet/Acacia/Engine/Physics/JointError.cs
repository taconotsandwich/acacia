namespace Acacia.Engine.Physics;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>Why the engine refused a call on a joint.</summary>
public enum JointError : byte
{
    /// <summary>An axis, limit, motor or distance of the kind is out of its range.</summary>
    InvalidKind = 0,

    /// <summary>An anchor has a component that is NaN or infinite.</summary>
    InvalidAnchor = 1,

    /// <summary>The break force is NaN, infinite or negative.</summary>
    InvalidBreakForce = 2,

    /// <summary>The break torque is NaN, infinite or negative.</summary>
    InvalidBreakTorque = 3,

    /// <summary>The node is dead or has no joint.</summary>
    MissingJoint = 4,
}
#endif

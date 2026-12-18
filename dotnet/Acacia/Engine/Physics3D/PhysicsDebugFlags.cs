namespace Acacia.Engine.Physics3D;

[Flags]
public enum PhysicsDebugFlags : uint
{
    None = 0,
    ColliderShapes = 1 << 0,
    ColliderBounds = 1 << 1,
    ContactPoints = 1 << 2,
    ContactNormals = 1 << 3,
    JointAnchors = 1 << 4,
    JointLimits = 1 << 5,
    CenterOfMass = 1 << 6,
    VelocityVectors = 1 << 7,
    SleepingState = 1 << 8,
    CharacterShape = 1 << 9,
    All = uint.MaxValue,
}

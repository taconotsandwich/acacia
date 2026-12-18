using System.Numerics;

namespace Acacia.Engine.Input;

/// <summary>A position and orientation value reported by spatial input providers.</summary>
public readonly record struct InputPose(Vector3 Position, Quaternion Rotation);

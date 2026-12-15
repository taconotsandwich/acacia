using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Editor.Viewports;

public readonly record struct ViewportCameraState(
    Vector3 Position,
    Quaternion Rotation,
    float FieldOfView,
    float OrthographicSize,
    bool Orthographic,
    float Near,
    float Far
);

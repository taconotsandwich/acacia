using System.Numerics;
using Acacia.Editor.World;
using Acacia.Engine.Rendering;

namespace Acacia.Editor.Viewports;

public sealed record PickResult(
    bool Hit,
    NodeRef Node,
    Vector3 WorldPosition,
    Vector3 WorldNormal);

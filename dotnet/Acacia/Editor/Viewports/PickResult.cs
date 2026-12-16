using System.Numerics;
using Acacia.Editor.World;

namespace Acacia.Editor.Viewports;

public sealed record PickResult(bool Hit, NodeRef Node, Vector3 WorldPosition, Vector3 WorldNormal);

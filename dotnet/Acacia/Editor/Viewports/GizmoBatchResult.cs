using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Viewports;

internal sealed record GizmoBatchResult(IReadOnlyList<GizmoShape> Shapes, IReadOnlyList<string> Errors);

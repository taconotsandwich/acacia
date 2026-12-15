using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Viewports;

internal sealed record GizmoBatch(
    string Component,
    IReadOnlyList<GizmoBatchTarget> Targets,
    IReadOnlyList<GizmoRun> Runs
);

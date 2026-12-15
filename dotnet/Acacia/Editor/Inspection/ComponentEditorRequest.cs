using System.Text.Json.Nodes;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

/// <summary>One hook the native editor asks a component editor to run.</summary>
internal sealed record ComponentEditorRequest(
    string Hook,
    string ComponentType,
    string? Changed,
    JsonObject Values)
{
    public const string AddedHook = "added";
    public const string ValidateHook = "validate";
    public const string ChangedHook = "changed";
    public const string FrameBoundsHook = "frameBounds";
}

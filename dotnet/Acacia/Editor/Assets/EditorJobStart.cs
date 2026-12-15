using Acacia.Engine.Rendering;

namespace Acacia.Editor.Assets;

/// <summary>
/// The job a route started. A session with no background services does the work
/// before it answers, and <see cref="JobId"/> is then null.
/// </summary>
public sealed record EditorJobStart(
    ulong? JobId,
    string Message);

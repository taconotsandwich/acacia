namespace Acacia.Editor.Assets;

/// <summary>
/// The job a route started, as <c>observe</c> and the editor's Tasks panel name
/// it. <see cref="JobId"/> is null when the work was over before the route
/// answered, as in a session with no background services.
/// </summary>
public sealed record EditorJobStart(string? JobId, string Message);

namespace Acacia.Editor.World;

/// <summary>
/// Describes a change to the open world document.
/// <see cref="PreviousPath"/> and <see cref="CurrentPath"/> report the same
/// project-relative path or <see langword="null"/> that
/// <see cref="WorldDocument"/> answers for the world (including an unsaved
/// world). Reloading or reverting the open world raises an event whose
/// <see cref="PreviousPath"/> and <see cref="CurrentPath"/> are equal.
/// </summary>
public sealed record WorldChangedEvent(string? PreviousPath, string? CurrentPath);

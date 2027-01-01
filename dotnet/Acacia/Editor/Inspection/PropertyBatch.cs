namespace Acacia.Editor.Inspection;

/// <summary>Snapshot-consistent batch read result stamped with the world node <paramref name="Revision"/>.</summary>
public sealed record PropertyBatch(EditorRevision Revision, IReadOnlyList<PropertyRead> Values);

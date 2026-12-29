namespace Acacia.Editor.Inspection;

/// <summary>Value of one queried property across the target nodes.</summary>
public readonly record struct PropertyRead(PropertyValue Value, bool HasMultipleValues);

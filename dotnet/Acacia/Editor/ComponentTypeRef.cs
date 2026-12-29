namespace Acacia.Editor;

/// <summary>
/// Stable editor-side component identifier. The editor may discover schemas through CoreCLR reflection,
/// generated metadata, or explicit plugin registration, but persistent operations use this stable identifier.
/// </summary>
public readonly record struct ComponentTypeRef(string StableId, string DisplayName)
{
    public bool IsEmpty => string.IsNullOrWhiteSpace(StableId);

    public static ComponentTypeRef Empty => default;

    public bool Equals(ComponentTypeRef other) =>
        string.Equals(StableId ?? string.Empty, other.StableId ?? string.Empty, StringComparison.Ordinal);

    public override int GetHashCode() => StringComparer.Ordinal.GetHashCode(StableId ?? string.Empty);

    public override string ToString() =>
        string.IsNullOrWhiteSpace(DisplayName) ? StableId ?? string.Empty : DisplayName;
}

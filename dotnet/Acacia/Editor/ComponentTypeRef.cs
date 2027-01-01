namespace Acacia.Editor;

/// <summary>
/// Stable editor-side component identifier. The editor may discover schemas through CoreCLR reflection,
/// generated metadata, or explicit plugin registration, but persistent operations use this stable identifier,
/// and two references to one identifier are equal whatever their display names.
/// </summary>
public readonly record struct ComponentTypeRef
{
    private readonly string? _stableId;

    public ComponentTypeRef(string stableId, string displayName)
    {
        _stableId = string.IsNullOrWhiteSpace(stableId) ? null : stableId;
        DisplayName = displayName;
    }

    public string StableId => _stableId ?? string.Empty;

    public string DisplayName { get; }

    /// <summary>Whether this names no component, as <c>default</c> and any blank identifier do.</summary>
    public bool IsEmpty => _stableId is null;

    public bool Equals(ComponentTypeRef other) => string.Equals(_stableId, other._stableId, StringComparison.Ordinal);

    public override int GetHashCode() => StringComparer.Ordinal.GetHashCode(StableId);

    public override string ToString() => string.IsNullOrWhiteSpace(DisplayName) ? StableId : DisplayName;
}

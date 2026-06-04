namespace Acacia.Engine;

/// <summary>Stable identity for a live node instance.</summary>
public readonly record struct NodeId(Guid Value)
{
    public bool IsEmpty => Value == Guid.Empty;

    public static NodeId Empty => default;

    public static NodeId Parse(string value)
    {
        ArgumentNullException.ThrowIfNull(value);
        if (TryParse(value, out var id))
            return id;

        throw new FormatException($"'{value}' is not a valid node id.");
    }

    public static bool TryParse(string? value, out NodeId id)
    {
        if (!string.IsNullOrWhiteSpace(value) && Guid.TryParse(value, out var guid) && guid != Guid.Empty)
        {
            id = new NodeId(guid);
            return true;
        }

        id = Empty;
        return false;
    }

    public override string ToString() => IsEmpty ? string.Empty : Value.ToString();
}

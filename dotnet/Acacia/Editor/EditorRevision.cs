using System.Globalization;

namespace Acacia.Editor;

/// <summary>
/// One state of a world node or an asset source, as the editor read it. Pass it back with an edit to
/// have the edit refused once the state is another. Revisions say only whether two states are the
/// same: they have no order.
/// </summary>
public readonly record struct EditorRevision
{
    private readonly string? _value;

    internal EditorRevision(string value)
    {
        _value = string.IsNullOrWhiteSpace(value) ? null : value;
    }

    internal EditorRevision(ulong value)
        : this(value.ToString(CultureInfo.InvariantCulture)) { }

    public bool IsEmpty => _value is null;

    /// <summary>The number the host counts world edits with.</summary>
    /// <exception cref="ArgumentException">The revision is not one the inspector read.</exception>
    internal ulong WorldNumber =>
        ulong.TryParse(_value, NumberStyles.None, CultureInfo.InvariantCulture, out ulong number)
            ? number
            : throw new ArgumentException($"'{this}' is not a revision read through Inspector.");

    public override string ToString() => _value ?? string.Empty;
}

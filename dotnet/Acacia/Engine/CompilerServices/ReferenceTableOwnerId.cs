using System.ComponentModel;
using System.Globalization;

namespace Acacia.Engine.CompilerServices;

/// <summary>The owner of the reference table that holds a reference object.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public readonly record struct ReferenceTableOwnerId(ulong Value)
{
    public override string ToString() => Value.ToString(CultureInfo.InvariantCulture);
}

using System.ComponentModel;
using System.Globalization;

namespace Acacia.Engine.CompilerServices;

/// <summary>The id of one reference object in its table. Zero is no object.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public readonly record struct ReferenceId(ulong Value)
{
    public override string ToString() => Value.ToString(CultureInfo.InvariantCulture);
}

using System.ComponentModel;
using System.Globalization;

namespace Acacia.Engine.CompilerServices;

/// <summary>The type id of one reference class, which names its layout family.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public readonly record struct ReferenceTypeId(ulong Value)
{
    public override string ToString() => Value.ToString(CultureInfo.InvariantCulture);
}

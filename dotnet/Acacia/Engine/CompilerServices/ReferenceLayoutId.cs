using System.ComponentModel;
using System.Globalization;

namespace Acacia.Engine.CompilerServices;

/// <summary>The fingerprint of the stored layout of one reference class.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public readonly record struct ReferenceLayoutId(ulong Value)
{
    public override string ToString() => Value.ToString(CultureInfo.InvariantCulture);
}

using System.ComponentModel;

namespace Acacia.Engine;

[EditorBrowsable(EditorBrowsableState.Never)]
public enum ReferenceFieldRole : byte
{
    Fixed = 0,
    DynamicElement = 1,
    DynamicValue = 2,
}

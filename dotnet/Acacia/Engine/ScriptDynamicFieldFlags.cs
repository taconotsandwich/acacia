
namespace Acacia.Engine;

[Flags]
internal enum ScriptDynamicFieldFlags : ushort
{
    None = 0,
    IsNull = 1,
    ContainsReferences = 2,
}

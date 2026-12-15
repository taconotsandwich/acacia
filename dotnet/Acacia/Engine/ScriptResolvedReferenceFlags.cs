
namespace Acacia.Engine;

[Flags]
internal enum ScriptResolvedReferenceFlags : ushort
{
    None = 0,
    Null = 1,
    HandlePresent = 2,
    NamePresent = 4,
}

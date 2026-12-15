
namespace Acacia.Engine;

[Flags]
internal enum ScriptFetchFlags : ushort
{
    None = 0,
    Fixed = 1,
    AllDynamic = 2,
    ResolveReferences = 4,
    MetadataOnly = 8,
}

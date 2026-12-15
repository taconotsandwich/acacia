
namespace Acacia.Engine;

[Flags]
internal enum ScriptDispatchEntryFlags : uint
{
    None = 0,
    Start = 1,
    Invoke = 2,
}

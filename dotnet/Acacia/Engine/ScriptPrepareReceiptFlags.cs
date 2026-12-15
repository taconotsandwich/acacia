
namespace Acacia.Engine;

[Flags]
internal enum ScriptPrepareReceiptFlags : uint
{
    None = 0,
    CreatedTable = 1,
    NoTable = 2,
    HasRetirements = 4,
}

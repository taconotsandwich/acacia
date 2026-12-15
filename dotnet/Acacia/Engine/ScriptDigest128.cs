namespace Acacia.Engine;

internal readonly record struct ScriptDigest128(ulong Low, ulong High)
{
    internal bool IsZero => Low == 0 && High == 0;
}

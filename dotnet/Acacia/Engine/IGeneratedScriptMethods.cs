namespace Acacia.Engine;

/// <summary>Implemented by generated script method dispatchers.</summary>
public interface IGeneratedScriptMethods
{
    void InvokeScriptMethod(ulong methodId, ReadOnlySpan<byte> arguments);
}

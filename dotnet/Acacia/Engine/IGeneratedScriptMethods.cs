namespace Acacia.Engine;

/// <summary>Implemented by generated script method dispatchers.</summary>
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public interface IGeneratedScriptMethods
{
    void InvokeScriptMethod(ulong methodId, ReadOnlySpan<byte> arguments);
}

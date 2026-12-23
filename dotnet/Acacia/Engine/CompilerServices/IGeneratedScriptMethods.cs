using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>Implemented by generated script method dispatchers.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public interface IGeneratedScriptMethods
{
    void InvokeScriptMethod(ulong methodId, ReadOnlySpan<byte> arguments);
}

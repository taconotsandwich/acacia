using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>Builds a generated map frame from one step's samples and passes it to <paramref name="handler"/>.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public delegate void InputStepInvoker<THandler>(THandler handler, in InputStepSamples samples)
    where THandler : Delegate;

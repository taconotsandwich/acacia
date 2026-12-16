using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>Builds a generated map frame from one step's samples and passes it to <paramref name="handler"/>.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public delegate void InputStepInvoker<THandler>(THandler handler, in InputStepSamples samples)
    where THandler : Delegate;

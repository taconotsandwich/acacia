using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public delegate T AcaciaReferenceAggregateDecoder<T>(byte[] payload, AcaciaReferenceValueResolver resolver);

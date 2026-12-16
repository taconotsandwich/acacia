using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

[EditorBrowsable(EditorBrowsableState.Never)]
public delegate T AcaciaReferenceAggregateDecoder<T>(byte[] payload, AcaciaReferenceValueResolver resolver);

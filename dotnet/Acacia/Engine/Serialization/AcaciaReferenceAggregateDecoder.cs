using System.ComponentModel;

namespace Acacia.Engine.Serialization;

[EditorBrowsable(EditorBrowsableState.Never)]
public delegate T AcaciaReferenceAggregateDecoder<T>(
    byte[] payload,
    AcaciaReferenceValueResolver resolver);

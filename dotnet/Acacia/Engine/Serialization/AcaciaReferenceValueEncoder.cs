using System.ComponentModel;

namespace Acacia.Engine.Serialization;

[EditorBrowsable(EditorBrowsableState.Never)]
public delegate void AcaciaReferenceValueEncoder<T>(
    AcaciaReferenceValueWriter writer,
    T value);

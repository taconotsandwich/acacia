using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

[EditorBrowsable(EditorBrowsableState.Never)]
public delegate void AcaciaReferenceValueEncoder<T>(AcaciaReferenceValueWriter writer, T value);

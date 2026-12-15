using System.ComponentModel;

namespace Acacia.Engine.Serialization;

[EditorBrowsable(EditorBrowsableState.Never)]
public delegate object? AcaciaReferenceValueResolver(
    string aggregatePath,
    ulong referenceId);

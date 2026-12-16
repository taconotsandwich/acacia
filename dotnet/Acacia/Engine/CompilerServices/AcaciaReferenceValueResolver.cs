using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

[EditorBrowsable(EditorBrowsableState.Never)]
public delegate object? AcaciaReferenceValueResolver(string aggregatePath, ulong referenceId);

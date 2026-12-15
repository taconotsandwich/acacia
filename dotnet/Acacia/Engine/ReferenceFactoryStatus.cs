using System.ComponentModel;

namespace Acacia.Engine;

[EditorBrowsable(EditorBrowsableState.Never)]
public enum ReferenceFactoryStatus : byte
{
    MissingFactory = 0,
    Created = 1,
}

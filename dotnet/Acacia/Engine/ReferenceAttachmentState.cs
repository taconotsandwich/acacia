using System.ComponentModel;

namespace Acacia.Engine;

[EditorBrowsable(EditorBrowsableState.Never)]
public enum ReferenceAttachmentState : byte
{
    Detached = 0,
    Attached = 1,
    Collected = 2,
}

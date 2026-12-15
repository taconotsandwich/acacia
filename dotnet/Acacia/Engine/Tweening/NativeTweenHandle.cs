using System.Runtime.InteropServices;

namespace Acacia.Engine.Tweening;

internal abstract class NativeTweenHandle : SafeHandle
{
    private readonly ulong _id;

    protected NativeTweenHandle(ulong id)
        : base(IntPtr.Zero, true)
    {
        _id = id;
        if (id != 0)
            SetHandle(new IntPtr(1));
    }

    internal ulong Id => _id;

    public sealed override bool IsInvalid => _id == 0;

    protected void Acquire(out bool retained)
    {
        retained = false;
        DangerousAddRef(ref retained);
    }
}

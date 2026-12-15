using System.Numerics;

namespace Acacia.Engine.Tweening;

internal sealed class TweenOutputBinding
{
    private readonly OutputLease _lease;
    private readonly Action<Vector4> _callback;
    private readonly ValueShape _shape;
    internal ulong Id { get; }

    private TweenOutputBinding(ulong leaseId, ulong id, ValueShape shape, Action<Vector4> callback)
    {
        _lease = new(leaseId);
        Id = id;
        _shape = shape;
        _callback = callback;
    }

    internal static unsafe TweenOutputBinding Create<T>(T initialValue, Action<T> callback)
        where T : unmanaged
    {
        Vector4 value = TweenTypedValue<T>.Pack(initialValue);
        ValueShape shape = TweenTypedValue<T>.Shape;
        ulong leaseId = 0;
        ulong id = 0;
        TweenLease.Check(
            NativeMethods.acacia_tween_output_create(
                (byte)shape,
                value.X,
                value.Y,
                value.Z,
                value.W,
                (IntPtr)(&leaseId),
                (IntPtr)(&id)
            )
        );
        return new(leaseId, id, shape, value => callback(TweenTypedValue<T>.Unpack(value)));
    }

    internal void Invoke(byte shape, Vector4 value)
    {
        if (shape != (byte)_shape)
            throw TweenErrors.Create(TweenError.TypeMismatch, "Output sample type changed.");
        _callback(value);
        GC.KeepAlive(_lease);
    }

    private sealed class OutputLease : NativeTweenHandle
    {
        internal OutputLease(ulong id)
            : base(id) { }

        protected override bool ReleaseHandle() => NativeMethods.acacia_tween_output_release(Id) == StatusCode.Ok;
    }
}

using System.Numerics;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Tweening;

public static partial class TweenTargets
{
    /// <summary>Create a native value destination with a deferred typed setter.</summary>
    /// <remarks>
    /// The initial value seeds retained native storage. Later plays capture its
    /// latest sampled value. Writes coalesce until DrainCallbacks, including
    /// seeking and preview, and run before marker and termination callbacks.
    /// Reset discards undelivered runtime samples and delivers preview restoration.
    /// </remarks>
    public static TweenTarget<T> Output<T>(T initialValue, Action<T> output) where T : unmanaged
    {
        ArgumentNullException.ThrowIfNull(output);
        return new(new(default, Output: TweenOutputBinding.Create(initialValue, output)));
    }
}

internal sealed class TweenOutputBinding
{
    private readonly OutputLease _lease;
    private readonly Action<Vector4> _callback;
    private readonly TweenValueKind _kind;
    internal ulong Id { get; }

    private TweenOutputBinding(IntPtr pointer, ulong id, TweenValueKind kind, Action<Vector4> callback)
    { _lease = new(pointer); Id = id; _kind = kind; _callback = callback; }

    internal static unsafe TweenOutputBinding Create<T>(T initialValue, Action<T> callback) where T : unmanaged
    {
        Vector4 value = TweenTypedValue<T>.Pack(initialValue);
        TweenValueKind kind = TweenTypedValue<T>.Kind;
        IntPtr pointer = IntPtr.Zero;
        ulong id = 0;
        TweenLease.Check(NativeMethods.acacia_tween_output_create((byte)kind, value.X, value.Y, value.Z, value.W,
            (IntPtr)(&pointer), (IntPtr)(&id)));
        return new(pointer, id, kind, value => callback(TweenTypedValue<T>.Unpack(value)));
    }

    internal void Invoke(byte kind, Vector4 value)
    {
        if (kind != (byte)_kind) throw TweenErrors.Create(TweenError.TypeMismatch, "Output sample type changed.");
        _callback(value);
        GC.KeepAlive(_lease);
    }

    private sealed class OutputLease : SafeHandle
    {
        internal OutputLease(IntPtr pointer) : base(IntPtr.Zero, true) => SetHandle(pointer);
        public override bool IsInvalid => handle == IntPtr.Zero;
        protected override bool ReleaseHandle() => NativeMethods.acacia_tween_output_release(handle) == StatusCode.Ok;
    }
}

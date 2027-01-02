#nullable enable
using System.Text;
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

internal static unsafe class Animation2DInterop
{
    private const int InitialUtf8Capacity = 128;

    internal static bool ReadBoolByte(byte value, string name)
    {
        if (value > 1)
            throw new InvalidOperationException($"{name} returned invalid boolean byte {value}.");
        return value != 0;
    }

    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw Failure(status, message);
    }

    /// <summary>The failure of a native 2D animation call, as the exception that names its reason.</summary>
    internal static InvalidOperationException Failure(StatusCode status, string message) =>
        AnimationRefusals.Failure(status, message, static (kind, code, text) =>
            kind switch
            {
                RefusalKind.Animator2D => new Animator2DException((Animator2DError)code, text),
                RefusalKind.SpritePlay => new SpritePlayException((SpritePlayError)code, text),
                RefusalKind.RuntimeSkin2D => new RuntimeSkin2DException((RuntimeSkin2DError)code, text),
                _ => null,
            }
        );

    internal static string ReadUtf8(Func<IntPtr, int, IntPtr, StatusCode> reader, string message)
    {
        byte* stackBuf = stackalloc byte[InitialUtf8Capacity];
        uint required = 0;
        StatusCode status = reader((IntPtr)stackBuf, InitialUtf8Capacity, (IntPtr)(&required));
        if (status == StatusCode.Ok)
            return required == 0 ? string.Empty : Encoding.UTF8.GetString(stackBuf, (int)required);

        if (status == StatusCode.InvalidArgument && required > InitialUtf8Capacity)
        {
            byte[] heap = new byte[required];
            fixed (byte* ptr = heap)
            {
                uint second = 0;
                ThrowIfFailed(reader((IntPtr)ptr, heap.Length, (IntPtr)(&second)), message);
                return second == 0 ? string.Empty : Encoding.UTF8.GetString(ptr, (int)second);
            }
        }

        ThrowIfFailed(status, message);
        return string.Empty;
    }

    internal static void WriteUtf8(string value, Func<IntPtr, int, StatusCode> writer, string message)
    {
        ArgumentNullException.ThrowIfNull(value);
        if (value.Length == 0)
        {
            ThrowIfFailed(writer(IntPtr.Zero, 0), message);
            return;
        }
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(value);
        fixed (byte* ptr = bytes)
        {
            ThrowIfFailed(writer((IntPtr)ptr, bytes.Length), message);
        }
    }
}

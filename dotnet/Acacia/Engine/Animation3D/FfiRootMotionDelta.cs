#nullable enable
using System.Runtime.InteropServices;

namespace Acacia.Engine.Animation3D;

/// <summary>FFI-safe root motion delta matching Rust FfiRootMotionDelta layout.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct FfiRootMotionDelta
{
    public float TranslationX,
        TranslationY,
        TranslationZ;
    public float RotationX,
        RotationY,
        RotationZ,
        RotationW;
}

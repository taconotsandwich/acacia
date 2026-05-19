using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// C# mirror of the Rust BuiltinSyncBlob layout. Each script's field blob
/// contains a fixed 104-byte builtin section at the offset supplied by Rust,
/// plus any trailing padding required by the blob alignment.
/// </summary>
internal static class BuiltinSync
{
    internal const int Size = 104;

    internal const uint DirtyTransform = 1;
    internal const uint DirtyCamera = 2;
    internal const uint DirtyRigidbody = 4;

    internal const uint HasTransform = 1;
    internal const uint HasCamera = 2;
    internal const uint HasRigidbody = 4;

    // Offsets within the builtin section.
    internal const int OffsetDirtyBits = 0;
    internal const int OffsetHasBits = 4;
    internal const int OffsetTransform = 8;
    internal const int OffsetCamera = 48;
    internal const int OffsetRigidbody = 76;

    /// <summary>
    /// The currently-dispatching script. Set before each script callback
    /// (Update, FixedUpdate, LateUpdate, etc.) and cleared after. Component
    /// wrappers check this to decide between local cached fields and FFI.
    /// </summary>
    [ThreadStatic]
    internal static AcaciaScript? CurrentScript;
}

/// <summary>
/// Matches Rust SyncTransform (40 bytes): position [f32;3], rotation [f32;4], scale [f32;3].
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal struct SyncTransform
{
    public float PositionX, PositionY, PositionZ;
    public float RotationX, RotationY, RotationZ, RotationW;
    public float ScaleX, ScaleY, ScaleZ;
}

/// <summary>
/// Matches Rust SyncCamera (28 bytes).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal struct SyncCamera
{
    public float Fov;
    public float Aspect;
    public float OrthographicSize;
    public float Near;
    public float Far;
    public int Priority;
    public byte Enabled;
    public byte ProjectionType;
    private byte _pad0;
    private byte _pad1;
}

/// <summary>
/// Matches Rust SyncRigidbody (28 bytes).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal struct SyncRigidbody
{
    public float GravityScale;
    public float LinearDamping;
    public float AngularDamping;
    public float MassOverride;
    public byte FreezeRotationX, FreezeRotationY, FreezeRotationZ;
    public byte FreezePositionX, FreezePositionY, FreezePositionZ;
    public byte BodyType;
    public byte CcdEnabled;
    public byte HasMassOverride;
    private byte _pad0;
    private byte _pad1;
    private byte _pad2;
}

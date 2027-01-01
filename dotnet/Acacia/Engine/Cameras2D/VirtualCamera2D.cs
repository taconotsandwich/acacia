using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Cameras2D;

/// <summary>
/// A lightweight 2D virtual camera that declares a target pose and lens without
/// owning the actual Camera2D component.
/// </summary>
[Icon(EditorIcons.Camera)]
public sealed partial class VirtualCamera2D : AcaciaScript2D, IOnEnable, IOnDisable, IOnDestroy
{
    private static readonly VirtualCameraRegistry<VirtualCamera2D> Registry = new();

    /// <summary>Higher priority wins. Ties break by the lower entity.</summary>
    public int Priority;

    /// <summary>Channel(s) this vcam broadcasts on. A brain considers it when its ChannelMask overlaps.</summary>
    public CameraChannel OutputChannel = CameraChannel.Default;

    /// <summary>Orthographic zoom factor. Larger values zoom in.</summary>
    public float Zoom = 1f;

    // Script fields store colors as RGBA vectors; ClearColor reads and writes them as a Color.
    [SerializeField]
    private Vector4 _clearColor = new(0f, 0f, 0f, 1f);

    /// <summary>The color the 2D camera clears to.</summary>
    public Color ClearColor
    {
        get => new(_clearColor.X, _clearColor.Y, _clearColor.Z, _clearColor.W);
        set => _clearColor = new Vector4(value.R, value.G, value.B, value.A);
    }

    /// <summary>All currently enabled 2D virtual cameras.</summary>
    internal static IReadOnlyList<VirtualCamera2D> All => Registry.All;

    void IOnEnable.OnEnable() => Registry.Register(this);

    void IOnDisable.OnDisable() => Registry.Deregister(this);

    void IOnDestroy.OnDestroy() => Registry.Deregister(this);

    internal static void ResetForPlayExit() => Registry.Reset();

    /// <summary>Compute this VCam's current 2D camera state.</summary>
    internal CameraState2D Evaluate()
    {
        CinemachineGuards.RequireCameraChannel(OutputChannel, nameof(OutputChannel));
        RuntimeReferenceGuards.RequirePositive(Zoom, nameof(Zoom));
        Color clearColor = ClearColor;
        EntityGuards.EnsureAlive(Entity);

        if (Transform2D is null)
            throw new InvalidOperationException(
                "VirtualCamera2D must be attached to a 2D transform before evaluation."
            );

        return new CameraState2D
        {
            Position = Transform2D.WorldPosition,
            Rotation = Transform2D.WorldRotation,
            Zoom = Zoom,
            ClearColor = clearColor,
        };
    }

    /// <summary>Test-only hook to clear the process-wide registry.</summary>
    internal static void ClearRegistryForTests()
    {
        ResetForPlayExit();
    }
}

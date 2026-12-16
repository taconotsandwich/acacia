using System.Numerics;
using Acacia.Engine.Cameras;

namespace Acacia.Engine.Cameras2D;

/// <summary>
/// A lightweight 2D virtual camera that declares a target pose and lens without
/// owning the actual Camera2D component.
/// </summary>
[Icon(EditorIcons.Camera)]
public sealed partial class VirtualCamera2D : AcaciaScript2D, IOnEnable, IOnDisable, IOnDestroy
{
    private static readonly VirtualCameraRegistry<VirtualCamera2D> Registry = new();

    /// <summary>Higher priority wins. Ties break by lowest entity index.</summary>
    public int Priority;

    /// <summary>Channel(s) this vcam broadcasts on. A brain considers it when its ChannelMask overlaps.</summary>
    public CameraChannel OutputChannel = CameraChannel.Default;

    /// <summary>Orthographic zoom factor. Larger values zoom in.</summary>
    public float Zoom = 1f;

    /// <summary>2D camera background color.</summary>
    public Vector4 BackgroundColor = new(0f, 0f, 0f, 1f);

    /// <summary>All currently enabled 2D virtual cameras.</summary>
    public static IReadOnlyList<VirtualCamera2D> All => Registry.All;

    /// <summary>A stable per-entity sort key used to break priority ties.</summary>
    public ulong EntityIndex
    {
        get
        {
            if (Entity.Inner.Bits == 0)
                throw new InvalidEntityException(0, "VirtualCamera2D is not attached to an entity.");
            return Entity.Inner.Bits;
        }
    }

    /// <inheritdoc/>
    public void OnEnable() => Registry.Register(this);

    /// <inheritdoc/>
    public void OnDisable() => Registry.Deregister(this);

    /// <inheritdoc/>
    public void OnDestroy() => Registry.Deregister(this);

    internal static void ResetForPlayExit() => Registry.Reset();

    /// <summary>Compute this VCam's current 2D camera state.</summary>
    public CameraState2D Evaluate()
    {
        CinemachineGuards.RequireCameraChannel(OutputChannel, nameof(OutputChannel));
        RuntimeReferenceGuards.RequirePositive(Zoom, nameof(Zoom));
        RuntimeReferenceGuards.RequireFiniteUnitColor(BackgroundColor, nameof(BackgroundColor));
        EntityGuards.EnsureAlive(Entity.Inner);

        if (Transform2D is null)
            throw new InvalidOperationException(
                "VirtualCamera2D must be attached to a 2D transform before evaluation."
            );

        return new CameraState2D
        {
            Position = Transform2D.WorldPosition,
            Rotation = Transform2D.WorldRotation,
            Zoom = Zoom,
            BackgroundColor = BackgroundColor,
        };
    }

    /// <summary>Test-only hook to clear the process-wide registry.</summary>
    internal static void ClearRegistryForTests()
    {
        ResetForPlayExit();
    }
}

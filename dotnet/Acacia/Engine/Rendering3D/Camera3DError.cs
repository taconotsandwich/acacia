#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>Why a <see cref="Camera3D"/> refused a value or a call.</summary>
public enum Camera3DError : byte
{
    /// <summary>Camera viewport width and height must be finite and positive.</summary>
    InvalidViewport = 0,

    /// <summary>Camera coordinate input must be finite.</summary>
    NonFiniteInput = 1,

    /// <summary>Point is at camera position.</summary>
    PointAtCameraPlane = 2,

    /// <summary>View-projection matrix is not invertible.</summary>
    SingularViewProjection = 3,

    /// <summary>Degenerate projection.</summary>
    DegenerateProjection = 4,

    /// <summary>Degenerate picking ray.</summary>
    DegenerateRay = 5,

    /// <summary>Picking ray is parallel to the camera plane.</summary>
    RayParallelToCameraPlane = 6,

    /// <summary>Entity is not alive.</summary>
    EntityDead = 7,

    /// <summary>Entity has no Camera3D component.</summary>
    MissingCamera = 8,

    /// <summary>Camera stack owner must use CameraRenderType.Base.</summary>
    NotBaseCamera = 9,

    /// <summary>Overlay camera must use CameraRenderType.Overlay.</summary>
    NotOverlayCamera = 10,

    /// <summary>Base camera cannot be added to its own overlay stack.</summary>
    SelfOverlay = 11,

    /// <summary>Camera overlay stack resource is unavailable.</summary>
    MissingOverlayStack = 12,

    /// <summary>Camera lens field of view must be finite and in (0, PI) radians.</summary>
    FieldOfViewOutOfRange = 13,

    /// <summary>Camera lens clip planes must be finite, the near one positive and the far one beyond it.</summary>
    ClipPlanesOutOfRange = 14,

    /// <summary>Camera lens sensor height must be finite and positive.</summary>
    SensorHeightOutOfRange = 15,

    /// <summary>Camera lens aperture must be finite and positive.</summary>
    ApertureOutOfRange = 16,

    /// <summary>Camera lens focus distance must be finite and positive.</summary>
    FocusDistanceOutOfRange = 17,

    /// <summary>Camera lens blade count must be at least 3.</summary>
    BladeCountOutOfRange = 18,

    /// <summary>Camera lens blade rotation must be finite.</summary>
    BladeRotationOutOfRange = 19,

    /// <summary>Camera lens blade curvature must be in 0 to 1.</summary>
    BladeCurvatureOutOfRange = 20,

    /// <summary>Camera focal length must be finite, positive and leave a field of view below PI.</summary>
    FocalLengthOutOfRange = 21,

    /// <summary>Camera aspect must be finite and positive.</summary>
    AspectOutOfRange = 22,

    /// <summary>Camera orthographic size must be finite and positive.</summary>
    OrthographicSizeOutOfRange = 23,

    /// <summary>Camera shutter time must be finite and positive.</summary>
    ShutterTimeOutOfRange = 24,

    /// <summary>Camera ISO must be finite and positive.</summary>
    IsoOutOfRange = 25,

    /// <summary>Camera exposure values and EV100 bounds must be finite.</summary>
    ExposureValueOutOfRange = 26,

    /// <summary>Camera exposure speeds must be finite and not negative.</summary>
    ExposureSpeedOutOfRange = 27,

    /// <summary>Camera exposure percentages must be in 0 to 100.</summary>
    ExposurePercentOutOfRange = 28,

    /// <summary>Camera viewport must be a non-empty rectangle inside the render target.</summary>
    ViewportOutOfRange = 29,
}

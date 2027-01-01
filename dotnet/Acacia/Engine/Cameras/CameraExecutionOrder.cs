namespace Acacia.Engine.Cameras;

/// <summary>
/// The <see cref="ExecutionOrderAttribute"/> values of the camera scripts. They come after the scripts that leave their
/// order at 0, so a target has moved before its camera follows it, and the brain reads each virtual camera last.
/// </summary>
internal static class CameraExecutionOrder
{
    internal const int Follow = 1000;
    internal const int Confiner = 1100;
    internal const int Brain = 1200;
}

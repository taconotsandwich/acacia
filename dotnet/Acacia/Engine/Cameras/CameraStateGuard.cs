namespace Acacia.Engine.Cameras;

internal delegate void CameraStateGuard<TState>(in TState state, string name);

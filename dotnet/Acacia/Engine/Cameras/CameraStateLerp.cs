namespace Acacia.Engine.Cameras;

internal delegate TState CameraStateLerp<TState>(in TState from, in TState to, float t);

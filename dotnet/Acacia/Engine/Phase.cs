namespace Acacia.Engine;

internal enum Phase : byte
{
    Update = 0,
    FixedUpdate = 1,
    LateUpdate = 2,
    PostRender = 3,
}

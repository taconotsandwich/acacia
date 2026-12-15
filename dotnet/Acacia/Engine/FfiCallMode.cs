namespace Acacia.Engine;

internal enum FfiCallMode
{
    Direct = 0,
    SnapshotRead = 1,
    CommandWrite = 2,
    Query = 3,
    EventBuffer = 4,
    AuthoringOnly = 5,
}

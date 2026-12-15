namespace Acacia.Engine;

public enum AssetState : byte
{
    NotLoaded = 0,
    Loading = 1,
    Loaded = 2,
    Failed = 3,
    Missing = 4,
}

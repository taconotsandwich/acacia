namespace Acacia.Engine;

internal sealed class AudioListenerVtable
{
    internal readonly Func<Entity, int> GetIndex;
    internal readonly Func<Entity, byte, StatusCode> SetIndex;
    internal readonly Func<Entity, float> GetWeight;
    internal readonly Func<Entity, float, StatusCode> SetWeight;
    internal readonly Func<Entity, float> GetVolume;
    internal readonly Func<Entity, float, StatusCode> SetVolume;
    internal readonly Func<Entity, IntPtr, StatusCode> GetZoneLayers;
    internal readonly Func<Entity, uint, StatusCode> SetZoneLayers;

    internal AudioListenerVtable(
        Func<Entity, int> getIndex,
        Func<Entity, byte, StatusCode> setIndex,
        Func<Entity, float> getWeight,
        Func<Entity, float, StatusCode> setWeight,
        Func<Entity, float> getVolume,
        Func<Entity, float, StatusCode> setVolume,
        Func<Entity, IntPtr, StatusCode> getZoneLayers,
        Func<Entity, uint, StatusCode> setZoneLayers
    )
    {
        GetIndex = getIndex;
        SetIndex = setIndex;
        GetWeight = getWeight;
        SetWeight = setWeight;
        GetVolume = getVolume;
        SetVolume = setVolume;
        GetZoneLayers = getZoneLayers;
        SetZoneLayers = setZoneLayers;
    }
}

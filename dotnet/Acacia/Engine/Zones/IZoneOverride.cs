namespace Acacia.Engine.Zones;

public interface IZoneOverride
{
    static abstract ZoneSchema Schema { get; }
    ZoneFieldBlock EncodeFields();
    static abstract IZoneOverride DecodeFields(ZoneFieldBlock block);
}

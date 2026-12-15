namespace Acacia.Engine.Zones;

public interface ZoneOverride
{
    static abstract ZoneSchema Schema { get; }
    ZoneFieldBlock EncodeFields();
    static abstract ZoneOverride DecodeFields(ZoneFieldBlock block);
}

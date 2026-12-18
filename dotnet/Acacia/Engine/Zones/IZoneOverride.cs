namespace Acacia.Engine.Zones;

public interface IZoneOverride
{
    static abstract SettingSchema Schema { get; }
    static abstract ZoneResolveMode ResolveMode { get; }
    SettingBlock EncodeFields();
    static abstract IZoneOverride DecodeFields(SettingBlock block);
}

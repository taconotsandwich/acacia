namespace Acacia.Engine.Zones;

public readonly record struct ZoneValue<T>(bool Overrides, T Value)
{
    public static ZoneValue<T> Inherit(T value) => new(false, value);
    public static ZoneValue<T> Set(T value) => new(true, value);
    public static ZoneValue<T> Default => Inherit(typeof(T) == typeof(string) ? (T)(object)string.Empty : default!);
}

public enum ZoneResolveMode { Ordered, Normalized }
public enum ZoneBlend { Lerp, Step }
public enum ZoneValueKind { Bool, I32, U32, F32, Vec2, Vec3, Vec4, Color, Enum, AssetReference, NameReference }
public enum ZoneErrorCode
{
    InvalidShape, InvalidTransform, InvalidValue, InvalidSchema, UnknownType, UnknownField,
    SchemaConflict, StaleBinding, StaleHandle, InsufficientCapacity, WrongThread, UnavailableContent,
}

public sealed class ZoneError : Exception
{
    public ZoneErrorCode Code { get; }
    public new EntityRef? Source { get; }
    public AssetId? Profile { get; }
    public string? TypeName { get; }
    public string? Field { get; }
    public ZoneError(ZoneErrorCode code, string message, EntityRef? source = null, AssetId? profile = null,
        string? typeName = null, string? field = null) : base(message)
    {
        Code = code; Source = source; Profile = profile; TypeName = typeName; Field = field;
    }
}

public interface ZoneOverride
{
    static abstract ZoneSchema Schema { get; }
    ZoneFieldBlock EncodeFields();
    static abstract ZoneOverride DecodeFields(ZoneFieldBlock block);
}

[AttributeUsage(AttributeTargets.Struct)]
public sealed class ZoneOverrideAttribute : Attribute
{
    public string TypeName { get; set; } = string.Empty;
    public ZoneResolveMode ResolveMode { get; set; }
}

[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
public sealed class ZoneFieldAttribute : Attribute
{
    public ZoneBlend Blend { get; set; }
    public string Label { get; set; } = string.Empty;
    public string Units { get; set; } = string.Empty;
    public double[] Range { get; set; } = Array.Empty<double>();
    public string? AssetType { get; set; }
    public string? NameScope { get; set; }
    public string[] EnumValues { get; set; } = Array.Empty<string>();
}

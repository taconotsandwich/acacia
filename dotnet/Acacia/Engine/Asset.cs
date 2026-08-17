using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public readonly record struct AssetId(Guid Value)
{
    public bool IsEmpty => Value == Guid.Empty;

    public static AssetId Empty => default;

    public static AssetId New() => new(Guid.NewGuid());

    public static AssetId From(Guid value)
    {
        if (value == Guid.Empty)
            throw new ArgumentException("Asset id must not be empty.", nameof(value));
        return new AssetId(value);
    }

    public static AssetId FromStableName(string value)
    {
        RuntimeReferenceGuards.RequireName(value, nameof(value));

        Span<byte> hash = stackalloc byte[32];
        ManagedSha256.HashData(RuntimeReferenceGuards.StrictUtf8.GetBytes(value), hash);

        Span<byte> uuid = stackalloc byte[16];
        hash[..16].CopyTo(uuid);
        uuid[6] = (byte)((uuid[6] & 0x0F) | 0x50);
        uuid[8] = (byte)((uuid[8] & 0x3F) | 0x80);

        unsafe
        {
            fixed (byte* ptr = uuid)
            {
                return new AssetId(UuidConvert.FromBigEndian(ptr));
            }
        }
    }

    public static AssetId Parse(string value)
    {
        ArgumentNullException.ThrowIfNull(value);
        if (TryParse(value, out var id))
            return id;

        throw new FormatException($"'{value}' is not a valid asset id.");
    }

    public static bool TryParse(string? value, out AssetId id)
    {
        if (!string.IsNullOrWhiteSpace(value) && Guid.TryParse(value, out var guid) && guid != Guid.Empty)
        {
            id = new AssetId(guid);
            return true;
        }

        id = Empty;
        return false;
    }

    public override string ToString() => IsEmpty ? string.Empty : Value.ToString();
}

public abstract class Asset
{
    public AssetId Id { get; internal set; }
}

[AttributeUsage(AttributeTargets.Class, Inherited = false)]
public sealed class AssetCatalogTypeAttribute : Attribute
{
    public AssetCatalogTypeAttribute(string key)
    {
        RuntimeReferenceGuards.RequireName(key, nameof(key));
        Key = key;
    }

    public string Key { get; }
}

public enum AssetState : byte
{
    NotLoaded = 0,
    Loading = 1,
    Loaded = 2,
    Failed = 3,
    Missing = 4,
}

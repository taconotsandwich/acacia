using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal interface IAssetRef
{
    AssetId Id { get; }
}

[StructLayout(LayoutKind.Sequential)]
public readonly record struct AssetRef<T>(AssetId Id) : IAssetRef where T : Asset
{
    public bool IsEmpty => Id.IsEmpty;

    public static AssetRef<T> Empty => default;

    public static AssetRef<T> From(AssetId id) => new(id);

    public static AssetRef<T> From(Guid id) => new(AssetId.From(id));

    public static AssetRef<T> Parse(string value) => new(AssetId.Parse(value));

    public static bool TryParse(string? value, out AssetRef<T> asset)
    {
        if (AssetId.TryParse(value, out var id))
        {
            asset = new AssetRef<T>(id);
            return true;
        }

        asset = Empty;
        return false;
    }

    public override string ToString() => IsEmpty ? $"AssetRef<{typeof(T).Name}>.Empty" : Id.ToString();
}

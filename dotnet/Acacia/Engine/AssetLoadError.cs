namespace Acacia.Engine;

public readonly record struct AssetLoadError
{
    public AssetLoadError(AssetId id, string message)
    {
        RuntimeReferenceGuards.RequireAssetId(id, nameof(id));
        RuntimeReferenceGuards.RequireName(message, nameof(message));
        Id = id;
        Message = message;
    }

    public AssetId Id { get; }

    public string Message { get; }
}

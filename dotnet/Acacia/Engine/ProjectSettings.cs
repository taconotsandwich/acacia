namespace Acacia.Engine;

/// <summary>Provides access to project-wide settings assets by their data type.</summary>
public static class ProjectSettings
{
    /// <summary>Retrieves the project settings instance of the specified type.</summary>
    /// <typeparam name="T">A settings data type decorated with <see cref="ProjectSettingsAttribute"/>.</typeparam>
    /// <returns>The cached or default settings instance.</returns>
    /// <exception cref="InvalidOperationException">
    /// Thrown if <typeparamref name="T"/> lacks a <see cref="ProjectSettingsAttribute"/>.
    /// </exception>
    public static T Get<T>()
        where T : AcaciaDataAsset, new()
    {
        if (!ProjectSettingsSlot<T>.TryGetAssetId(out var assetId))
            throw new InvalidOperationException("The requested data type is not a registered ProjectSettings type.");

        var cached = DataBridge.GetCached(assetId);
        if (cached is T typed)
            return typed;

        return new T { Id = assetId };
    }

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public static void RegisterGenerated<T>(string name)
        where T : AcaciaDataAsset, new()
    {
        ProjectSettingsSlot<T>.Register(AssetId.FromStableName($"settings://{name}"));
    }

    private static class ProjectSettingsSlot<T>
        where T : AcaciaDataAsset, new()
    {
        private static bool s_registered;
        private static AssetId s_assetId;

        internal static void Register(AssetId assetId)
        {
            s_registered = true;
            s_assetId = assetId;
        }

        internal static bool TryGetAssetId(out AssetId assetId)
        {
            assetId = s_assetId;
            return s_registered;
        }
    }
}

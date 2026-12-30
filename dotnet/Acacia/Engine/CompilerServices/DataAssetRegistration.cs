using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>Registration hooks emitted by the data-asset source generator.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static class DataAssetRegistration
{
    /// <summary>Bind a <c>[ProjectSettings]</c> data asset type to its settings key and type name.</summary>
    public static void RegisterProjectSettings<T>(string name, string typeName)
        where T : AcaciaDataAsset, new() => ProjectSettings.RegisterGenerated<T>(name, typeName);

    /// <summary>Register a generated <see cref="AcaciaDataAsset"/> subtype with its catalog type name.</summary>
    public static void RegisterDataAssetType<T>(string catalogTypeName)
        where T : Asset => Assets.RegisterDataAssetType<T>(catalogTypeName);
}

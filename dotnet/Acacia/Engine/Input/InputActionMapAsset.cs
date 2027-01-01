using Acacia.Engine.Serialization;

namespace Acacia.Engine.Input;

/// <summary>
/// An asset that contains a collection of input action maps, loaded from an action map definition file.
/// </summary>
[IgnoreUnknownKeys]
[AssetCatalogType("acacia.input.inputactionmap")]
public class InputActionMapAsset : AcaciaDataAsset { }

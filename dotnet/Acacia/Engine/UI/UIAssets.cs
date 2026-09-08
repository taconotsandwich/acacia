#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_UI
namespace Acacia.Engine.UI;

/// <summary>
/// A stylesheet a UI document draws its styling from. Carries no managed API:
/// it exists so a field can be typed
/// <c>AssetRef&lt;CascadingStyleSheetsAsset&gt;</c> and the editor's asset
/// picker can filter on the engine type.
/// </summary>
[AssetCatalogType("acacia.uicore.cascadingstylesheets")]
public sealed class CascadingStyleSheetsAsset : Asset;

/// <summary>
/// An immutable compiled UI document. Carries no managed API: it exists so a field
/// can be typed <c>AssetRef&lt;CompiledUiDocumentAsset&gt;</c> and the editor's asset
/// picker can filter on the engine type.
/// </summary>
[AssetCatalogType("acacia.uicore.compileduidocument")]
public sealed class CompiledUiDocumentAsset : Asset;
#endif

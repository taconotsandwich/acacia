#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_GRAPH
namespace Acacia.Engine.Graph;

/// <summary>
/// An authored node-graph view. Carries no managed API: it exists so a field
/// can be typed <c>AssetRef&lt;GraphViewAsset&gt;</c> and the editor's asset
/// picker can filter on the engine type.
/// </summary>
[AssetCatalogType("acacia.graphview.graphview")]
public sealed class GraphViewAsset : Asset;
#endif

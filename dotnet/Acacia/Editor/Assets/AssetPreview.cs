using Acacia.Engine;

namespace Acacia.Editor.Assets;

/// <summary>
/// Preview metadata and thumbnail pixels for a project asset.
/// </summary>
/// <param name="Asset">Identifier of the previewed asset.</param>
/// <param name="Width">
/// Pixel width of the asset itself, or <c>0</c> for an asset without intrinsic pixels such as a 3D model.
/// The thumbnail's own width is <see cref="EditorImage.Width"/> on <paramref name="Image"/>.
/// </param>
/// <param name="Height">
/// Pixel height of the asset itself, or <c>0</c> for an asset without intrinsic pixels such as a 3D model.
/// The thumbnail's own height is <see cref="EditorImage.Height"/> on <paramref name="Image"/>.
/// </param>
/// <param name="Image">
/// Host thumbnail pixels, or <c>null</c> only when the asset has no thumbnail.
/// </param>
public sealed record AssetPreview(AssetId Asset, int Width, int Height, EditorImage? Image);

namespace Acacia.Editor;

/// <summary>An asset preview operation as the native editor sends it.</summary>
internal sealed record AssetPreviewCall(string Operation, AssetPreviewCallArguments Arguments);

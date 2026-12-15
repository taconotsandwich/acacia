namespace Acacia.Editor;

internal static class EditorApi
{
    private static readonly AsyncLocal<IEditorBridge?> InstalledBridge = new();

    internal static IDisposable InstallBridge(IEditorBridge bridge)
    {
        var previous = InstalledBridge.Value;
        InstalledBridge.Value = bridge;
        return new EditorBridgeScope(previous);
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || (ACACIA_ENGINE_PACKAGE_ACACIA_UI && ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING)
    internal static IDisposable InstallNativeHost(IEditorHostTransport transport) =>
        InstallBridge(new EditorHostBridge(new NativeEditorHost(transport)));
#endif

    internal static T Invoke<T>(string api, params EditorApiArgument[] arguments)
    {
        var bridge = InstalledBridge.Value ?? throw new EditorBridgeUnavailableException();
        return bridge.Invoke<T>(api, ToArgumentDictionary(arguments));
    }

    internal static void Invoke(string api, params EditorApiArgument[] arguments)
    {
        var bridge = InstalledBridge.Value ?? throw new EditorBridgeUnavailableException();
        bridge.Invoke(api, ToArgumentDictionary(arguments));
    }

    internal static EditorApiArgument Arg(string name, object? value) => new(name, value);

    private static IReadOnlyDictionary<string, object?> ToArgumentDictionary(EditorApiArgument[] arguments)
    {
        if (arguments.Length == 0)
        {
            return EmptyArguments.Value;
        }

        return arguments.ToDictionary(argument => argument.Name, argument => argument.Value);
    }

    private sealed class EditorBridgeScope : IDisposable
    {
        private readonly IEditorBridge? previous;
        private bool disposed;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN2D
        private readonly Acacia.Engine.Terrain2D.IShapeOutlineQuery? previousOutline;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP3D
        private readonly Func<byte[]?, Acacia.Engine.Tilemap3D.ITileData3D>? previousTileData;
#endif

        internal EditorBridgeScope(IEditorBridge? previous)
        {
            this.previous = previous;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN2D
            previousOutline = Acacia.Engine.Terrain2D.ShapeOutline.Query.Value;
            Acacia.Engine.Terrain2D.ShapeOutline.Query.Value = new EditorShapeOutlineQuery();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP3D
            previousTileData = Acacia.Engine.Tilemap3D.TileData3D.Query.Value;
            Acacia.Engine.Tilemap3D.TileData3D.Query.Value = source => new EditorTileData3D(source);
#endif
        }

        public void Dispose()
        {
            if (disposed)
            {
                return;
            }

            InstalledBridge.Value = previous;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN2D
            Acacia.Engine.Terrain2D.ShapeOutline.Query.Value = previousOutline;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP3D
            Acacia.Engine.Tilemap3D.TileData3D.Query.Value = previousTileData;
#endif
            disposed = true;
        }
    }

    private static class EmptyArguments
    {
        internal static readonly IReadOnlyDictionary<string, object?> Value =
            new Dictionary<string, object?>();
    }
}

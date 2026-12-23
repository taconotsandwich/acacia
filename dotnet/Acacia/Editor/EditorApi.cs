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

    /// <summary>The host of the installed bridge, whose managers take the editor code's registrations.</summary>
    internal static NativeEditorHost NativeHost =>
        (InstalledBridge.Value as EditorHostBridge)?.NativeHost ?? throw new EditorBridgeUnavailableException();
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
        private readonly IEditorBridge? _previous;
        private bool _disposed;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN2D
        private readonly Acacia.Engine.Terrain2D.IShapeOutlineQuery? _previousOutline;
        private readonly Acacia.Engine.Curves.ISpline2DQuery? _previousSpline;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP3D
        private readonly Func<byte[]?, Acacia.Engine.Tilemap3D.ITileData3D>? _previousTileData;
#endif

        internal EditorBridgeScope(IEditorBridge? previous)
        {
            _previous = previous;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN2D
            _previousOutline = Acacia.Engine.Terrain2D.ShapeOutline.Query.Value;
            Acacia.Engine.Terrain2D.ShapeOutline.Query.Value = new Terrain2D.EditorShapeOutlineQuery();
            _previousSpline = Acacia.Engine.Curves.Spline2D.Query.Value;
            Acacia.Engine.Curves.Spline2D.Query.Value = new Terrain2D.EditorSpline2DQuery();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP3D
            _previousTileData = Acacia.Engine.Tilemap3D.TileData3D.Query.Value;
            Acacia.Engine.Tilemap3D.TileData3D.Query.Value = source => new Tilemap3D.EditorTileData3D(source);
#endif
        }

        public void Dispose()
        {
            if (_disposed)
            {
                return;
            }

            InstalledBridge.Value = _previous;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN2D
            Acacia.Engine.Terrain2D.ShapeOutline.Query.Value = _previousOutline;
            Acacia.Engine.Curves.Spline2D.Query.Value = _previousSpline;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP3D
            Acacia.Engine.Tilemap3D.TileData3D.Query.Value = _previousTileData;
#endif
            _disposed = true;
        }
    }

    private static class EmptyArguments
    {
        internal static readonly IReadOnlyDictionary<string, object?> Value = new Dictionary<string, object?>();
    }
}

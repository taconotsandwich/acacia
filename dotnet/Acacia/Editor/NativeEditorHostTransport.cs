using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace Acacia.Editor;

internal sealed partial class NativeEditorHostTransport : IEditorHostTransport, IDisposable
{
    private const string EditorLibName = "acacia_editor";

    private static readonly object ResolverGate = new();
    private static readonly Dictionary<string, string> RegisteredLibraryPaths = new(StringComparer.Ordinal);
    private static bool _resolverInstalled;

    private ulong _host;
    private bool _disposed;

    public NativeEditorHostTransport()
    {
        EnsureResolverInstalled();

        _host = NativeMethods.acacia_editor_host_create();
        if (_host == 0)
        {
            throw new InvalidOperationException("Native editor host creation returned an invalid handle.");
        }
    }

    internal static IDisposable RegisterLibraryPathForTesting(string libraryPath)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(libraryPath);
        EnsureResolverInstalled();

        lock (ResolverGate)
        {
            RegisteredLibraryPaths[EditorLibName] = libraryPath;
        }

        return new RegisteredLibraryPath(EditorLibName, libraryPath);
    }

    public string Dispatch(string requestJson)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);

        var requestBytes = Encoding.UTF8.GetBytes(requestJson);
        var requestHandle = System.Runtime.InteropServices.GCHandle.Alloc(requestBytes, GCHandleType.Pinned);
        NativeBuffer response;
        try
        {
            response = NativeMethods.acacia_editor_host_dispatch_json(
                _host,
                requestHandle.AddrOfPinnedObject(),
                (UIntPtr)requestBytes.Length
            );
        }
        finally
        {
            requestHandle.Free();
        }

        try
        {
            if (response.Ptr == nint.Zero || response.Len == UIntPtr.Zero)
            {
                return string.Empty;
            }

            var responseBytes = new byte[checked((int)response.Len)];
            Marshal.Copy(response.Ptr, responseBytes, 0, responseBytes.Length);
            return Encoding.UTF8.GetString(responseBytes);
        }
        finally
        {
            NativeMethods.acacia_editor_host_free_buffer(response.Id);
        }
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        NativeMethods.acacia_editor_host_destroy(_host);
        _host = 0;
        _disposed = true;
    }

    private static void EnsureResolverInstalled()
    {
        lock (ResolverGate)
        {
            if (_resolverInstalled)
            {
                return;
            }

            NativeLibrary.SetDllImportResolver(typeof(NativeEditorHostTransport).Assembly, static (libraryName, _, _) =>
                ResolveLibrary(libraryName)
            );
            _resolverInstalled = true;
        }
    }

    private static nint ResolveLibrary(string libraryName)
    {
        string? libraryPath;
        lock (ResolverGate)
        {
            RegisteredLibraryPaths.TryGetValue(libraryName, out libraryPath);
        }

        return libraryPath is null ? nint.Zero : NativeLibrary.Load(libraryPath);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeBuffer
    {
        public ulong Id;
        public nint Ptr;
        public UIntPtr Len;
    }

    private static partial class NativeMethods
    {
        [LibraryImport(EditorLibName)]
        [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
        internal static partial ulong acacia_editor_host_create();

        [LibraryImport(EditorLibName)]
        [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
        internal static partial uint acacia_editor_host_destroy(ulong host);

        [LibraryImport(EditorLibName)]
        [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
        internal static partial NativeBuffer acacia_editor_host_dispatch_json(
            ulong host,
            nint requestPtr,
            UIntPtr requestLen
        );

        [LibraryImport(EditorLibName)]
        [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
        internal static partial uint acacia_editor_host_free_buffer(ulong id);
    }

    private sealed class RegisteredLibraryPath : IDisposable
    {
        private readonly string _libraryName;
        private readonly string _libraryPath;
        private bool _disposed;

        public RegisteredLibraryPath(string libraryName, string libraryPath)
        {
            _libraryName = libraryName;
            _libraryPath = libraryPath;
        }

        public void Dispose()
        {
            if (_disposed)
            {
                return;
            }

            lock (ResolverGate)
            {
                if (
                    RegisteredLibraryPaths.TryGetValue(_libraryName, out var registeredPath)
                    && registeredPath == _libraryPath
                )
                {
                    RegisteredLibraryPaths.Remove(_libraryName);
                }
            }

            _disposed = true;
        }
    }
}

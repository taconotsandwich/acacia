#nullable enable
using System.Text;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Read-only source of ATIL tile blobs for <see cref="TiledNavMesh.SetStreamingSource"/>.
/// Mirrors Rust's <c>TileSource</c>.
/// </summary>
public abstract class TileSource
{
    private protected TileSource()
    {
    }

    internal abstract void Install(ulong tiledHandle);
}

/// <summary>
/// Filesystem-backed <see cref="TileSource"/> rooted at a directory of ATIL
/// files. Reads <c>tile_{x}_{z}.atil</c> unless a custom name pattern is given.
/// Mirrors Rust's <c>FilesystemTileSource</c>.
/// </summary>
public sealed class FilesystemTileSource : TileSource
{
    public string TileDirectory { get; }
    public string? NamePattern { get; }

    public FilesystemTileSource(string tileDirectory, string? namePattern = null)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(tileDirectory);
        if (namePattern is not null)
            ArgumentException.ThrowIfNullOrWhiteSpace(namePattern);
        TileDirectory = tileDirectory;
        NamePattern = namePattern;
    }

    internal override void Install(ulong tiledHandle)
    {
        byte[] dirBytes = ToNullTerminatedUtf8(TileDirectory);
        byte[]? patternBytes = NamePattern is null ? null : ToNullTerminatedUtf8(NamePattern);

        unsafe
        {
            fixed (byte* dirPtr = dirBytes)
            fixed (byte* patPtr = patternBytes)
            {
                byte ok = NativeMethods.acacia_nav3d_tiled_set_filesystem_source(
                    tiledHandle,
                    (IntPtr)dirPtr,
                    patternBytes is null ? IntPtr.Zero : (IntPtr)patPtr);
                if (!NavigationGuards.ReadBoolByte(ok, nameof(TiledNavMesh.SetStreamingSource)))
                    throw new InvalidOperationException(
                        NativeErrors.Describe("acacia_nav3d_tiled_set_filesystem_source failed"));
            }
        }
    }

    private static byte[] ToNullTerminatedUtf8(string value)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(value);
        byte[] terminated = new byte[utf8.Length + 1];
        Array.Copy(utf8, terminated, utf8.Length);
        return terminated;
    }
}

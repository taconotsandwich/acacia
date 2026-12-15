#nullable enable
using System.Text;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Read-only source of ATIL tile blobs for <see cref="TiledNavMesh.SetStreamingSource"/>.
/// Mirrors Rust's <c>TileSource</c> with factories for the built-in sources.
/// </summary>
public sealed class TileSource
{
    internal string TileDirectory { get; }
    internal string? NamePattern { get; }

    private TileSource(string tileDirectory, string? namePattern)
    {
        TileDirectory = tileDirectory;
        NamePattern = namePattern;
    }

    /// <summary>
    /// Create a filesystem-backed tile source rooted at <paramref name="tileDirectory"/>.
    /// Reads <c>tile_{x}_{z}.atil</c> unless <paramref name="namePattern"/> is given.
    /// </summary>
    public static TileSource Filesystem(string tileDirectory, string? namePattern = null)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(tileDirectory);
        if (namePattern is not null)
            ArgumentException.ThrowIfNullOrWhiteSpace(namePattern);
        return new TileSource(tileDirectory, namePattern);
    }

    internal void Install(ulong tiledHandle)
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

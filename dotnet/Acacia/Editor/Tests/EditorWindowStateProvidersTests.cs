using System.Security.Cryptography;
using System.Text;
using Xunit;
using WindowState = Acacia.Editor.EditorPluginBootstrap.EditorWindowState;

namespace Acacia.Editor.Tests;

public sealed class EditorWindowStateProvidersTests : IDisposable
{
    private readonly string _directory = Path.Combine(
        Path.GetTempPath(),
        "acacia-window-provider-tests-" + Guid.NewGuid().ToString("N")
    );

    public void Dispose()
    {
        if (Directory.Exists(_directory))
            Directory.Delete(_directory, recursive: true);
    }

    [Theory]
    [InlineData("Rust")]
    [InlineData("Linked")]
    public void Managed_reads_ignore_native_entries_and_writes_preserve_them_with_independent_keys(string provider)
    {
        Directory.CreateDirectory(_directory);
        string file = Path.Combine(_directory, "window-state.bin");
        byte[] payload = new byte[] { 7, 42 };
        using var bodyStream = new MemoryStream();
        using (var writer = new BinaryWriter(bodyStream, Encoding.UTF8, leaveOpen: true))
        {
            writer.Write("project");
            writer.Write(1);
            writer.Write(provider);
            writer.Write("same");
            writer.Write("same");
            writer.Write("NativeWindow");
            writer.Write(payload.Length);
            writer.Write(payload);
        }
        byte[] body = bodyStream.ToArray();
        using (var output = new BinaryWriter(File.Create(file), Encoding.UTF8))
        {
            output.Write("AEWS"u8);
            output.Write(EditorWindowStateStore.Version);
            output.Write(EditorWindowStateStore.CodecVersion);
            output.Write(body.Length);
            output.Write(body);
            output.Write(SHA256.HashData(body));
        }
        var store = new EditorWindowStateStore(new("project", file));
        Assert.Empty(store.Read());
        store.Write(new[] { new WindowState("same", "same", "ManagedWindow", new byte[] { 99 }) });
        Assert.Equal("ManagedWindow", Assert.Single(store.Read()).TypeName);
        using (var input = new BinaryReader(File.OpenRead(file), Encoding.UTF8))
        {
            input.ReadBytes(12);
            Assert.Equal("project", input.ReadString());
            Assert.Equal(2, input.ReadInt32());
            Assert.Equal(provider, input.ReadString());
            Assert.Equal("same", input.ReadString());
            Assert.Equal("same", input.ReadString());
            Assert.Equal("NativeWindow", input.ReadString());
            Assert.Equal(payload, input.ReadBytes(input.ReadInt32()));
        }
        store.Write(Array.Empty<WindowState>());
        Assert.Empty(store.Read());
    }
}

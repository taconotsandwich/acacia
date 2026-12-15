using System.Buffers.Binary;
using Xunit;
using WindowState = Acacia.Editor.EditorPluginBootstrap.EditorWindowState;

namespace Acacia.Editor.Tests;

public sealed class EditorWindowStateStoreTests : IDisposable
{
    private readonly string _root = Path.Combine(
        Path.GetTempPath(),
        "acacia-window-state-tests-" + Guid.NewGuid().ToString("N")
    );

    public void Dispose()
    {
        if (Directory.Exists(_root))
            Directory.Delete(_root, recursive: true);
    }

    private EditorWindowStateLocation Location(string identity = "project") =>
        new(identity, Path.Combine(_root, Guid.NewGuid().ToString("N"), "window-state.bin"));

    private static WindowState State(byte value = 42) => new("window", "window", "Fixture:Window", new[] { value });

    [Fact]
    public void A_new_store_reads_the_last_snapshot_with_independent_instances()
    {
        var location = Location();
        var extra = State(7) with { Id = "window:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" };
        new EditorWindowStateStore(location).Write(new[] { State(), extra });
        var states = new EditorWindowStateStore(location).Read();
        Assert.Equal(new[] { "window", extra.Id }, states.Select(state => state.Id));
        Assert.Equal(new byte[] { 42 }, states[0].Payload);
        Assert.Equal(new byte[] { 7 }, states[1].Payload);
        Assert.Equal("Fixture:Window", states[0].TypeName);
    }

    [Fact]
    public void Missing_state_is_empty_without_creating_directories()
    {
        var location = Location();
        Assert.Empty(new EditorWindowStateStore(location).Read());
        Assert.False(Directory.Exists(Path.GetDirectoryName(location.File)));
    }

    [Fact]
    public void State_from_another_project_is_refused()
    {
        var location = Location("first");
        new EditorWindowStateStore(location).Write(new[] { State() });
        var error = Assert.Throws<InvalidDataException>(() =>
            new EditorWindowStateStore(location with { ProjectIdentity = "second" }).Read()
        );
        Assert.Contains("another project", error.Message);
    }

    [Theory]
    [InlineData("magic")]
    [InlineData("version")]
    [InlineData("codec")]
    [InlineData("length")]
    [InlineData("checksum")]
    [InlineData("truncated")]
    [InlineData("trailing")]
    public void Corrupt_or_unknown_formats_are_refused(string mutation)
    {
        var location = Location();
        var store = new EditorWindowStateStore(location);
        store.Write(new[] { State() });
        byte[] bytes = File.ReadAllBytes(location.File);
        switch (mutation)
        {
            case "magic":
                bytes[0] ^= 1;
                break;
            case "version":
                BinaryPrimitives.WriteUInt16LittleEndian(bytes.AsSpan(4), EditorWindowStateStore.Version + 1);
                break;
            case "codec":
                BinaryPrimitives.WriteUInt16LittleEndian(bytes.AsSpan(6), EditorWindowStateStore.CodecVersion + 1);
                break;
            case "length":
                BinaryPrimitives.WriteInt32LittleEndian(bytes.AsSpan(8), 0);
                break;
            case "checksum":
                bytes[^1] ^= 1;
                break;
            case "truncated":
                bytes = bytes[..^1];
                break;
            case "trailing":
                bytes = bytes.Concat(new byte[] { 0 }).ToArray();
                break;
        }
        File.WriteAllBytes(location.File, bytes);
        var error = Assert.Throws<InvalidDataException>(() => store.Read());
        if (mutation is "version" or "codec")
        {
            ushort version =
                mutation == "version" ? EditorWindowStateStore.Version : EditorWindowStateStore.CodecVersion;
            Assert.EndsWith($"unsupported version {version + 1}; expected {version}.", error.Message);
        }
    }

    [Fact]
    public void Incomplete_pending_writes_leave_the_last_snapshot_readable()
    {
        var location = Location();
        var store = new EditorWindowStateStore(location);
        store.Write(new[] { State() });
        File.WriteAllBytes(location.File + ".pending", new byte[] { 1, 2 });
        Assert.Equal(new byte[] { 42 }, Assert.Single(new EditorWindowStateStore(location).Read()).Payload);
        store.Write(new[] { State(7) });
        Assert.Equal(new byte[] { 7 }, Assert.Single(new EditorWindowStateStore(location).Read()).Payload);
    }

    [Fact]
    public void Duplicate_instances_cannot_replace_a_valid_snapshot()
    {
        var location = Location();
        var store = new EditorWindowStateStore(location);
        store.Write(new[] { State() });
        byte[] before = File.ReadAllBytes(location.File);
        Assert.Throws<InvalidDataException>(() => store.Write(new[] { State(), State(7) }));
        Assert.Equal(before, File.ReadAllBytes(location.File));
    }

    [Fact]
    public void Storage_paths_are_owned_by_each_store_and_io_failure_preserves_the_snapshot()
    {
        var first = Location("first");
        var store = new EditorWindowStateStore(first);
        var second = new EditorWindowStateStore(Location("second"));
        store.Write(new[] { State() });
        Assert.Empty(second.Read());
        byte[] before = File.ReadAllBytes(first.File);
        Directory.CreateDirectory(first.File + ".pending");
        var error = Xunit.Record.Exception(() => store.Write(new[] { State(7) }));
        Assert.True(error is IOException or UnauthorizedAccessException);
        Assert.Equal(before, File.ReadAllBytes(first.File));
    }
}

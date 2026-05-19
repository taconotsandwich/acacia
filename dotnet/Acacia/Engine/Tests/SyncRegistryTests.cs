using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;

public class SyncRegistryTests : IDisposable
{
    public SyncRegistryTests()
    {
        SyncRegistry.Clear();
    }

    public void Dispose()
    {
        SyncRegistry.Clear();
    }

    [Fact]
    public void Register_And_TryGet_Returns_Entry()
    {
        SyncRegistry.Register(42UL, 8,
            static (obj, ptr) => { },
            static (ptr, obj) => { });

        Assert.True(SyncRegistry.TryGet(42UL, out var entry));
        Assert.Equal(8, entry.BlobSize);
    }

    [Fact]
    public void TryGet_Unregistered_Returns_False()
    {
        Assert.False(SyncRegistry.TryGet(999UL, out _));
    }

    [Fact]
    public void HasEntry_Returns_True_After_Register()
    {
        SyncRegistry.Register(10UL, 4,
            static (obj, ptr) => { },
            static (ptr, obj) => { });

        Assert.True(SyncRegistry.HasEntry(10UL));
    }

    [Fact]
    public void HasEntry_Returns_False_For_Unknown()
    {
        Assert.False(SyncRegistry.HasEntry(999UL));
    }

    [Fact]
    public void Clear_Removes_All_Entries()
    {
        SyncRegistry.Register(1UL, 4,
            static (obj, ptr) => { },
            static (ptr, obj) => { });
        SyncRegistry.Register(2UL, 8,
            static (obj, ptr) => { },
            static (ptr, obj) => { });

        SyncRegistry.Clear();

        Assert.False(SyncRegistry.HasEntry(1UL));
        Assert.False(SyncRegistry.HasEntry(2UL));
    }

    [Fact]
    public void ToEcs_Delegate_Is_Invoked()
    {
        bool toEcsCalled = false;
        SyncRegistry.Register(50UL, 4,
            (obj, ptr) => { toEcsCalled = true; },
            static (ptr, obj) => { });

        Assert.True(SyncRegistry.TryGet(50UL, out var entry));
        entry.ToEcs(new object(), nint.Zero);
        Assert.True(toEcsCalled);
    }

    [Fact]
    public void FromEcs_Delegate_Is_Invoked()
    {
        bool fromEcsCalled = false;
        SyncRegistry.Register(60UL, 4,
            static (obj, ptr) => { },
            (ptr, obj) => { fromEcsCalled = true; });

        Assert.True(SyncRegistry.TryGet(60UL, out var entry));
        entry.FromEcs(nint.Zero, new object());
        Assert.True(fromEcsCalled);
    }

    [Fact]
    public void Register_Overwrites_Previous_Entry()
    {
        SyncRegistry.Register(70UL, 4,
            static (obj, ptr) => { },
            static (ptr, obj) => { });
        SyncRegistry.Register(70UL, 16,
            static (obj, ptr) => { },
            static (ptr, obj) => { });

        Assert.True(SyncRegistry.TryGet(70UL, out var entry));
        Assert.Equal(16, entry.BlobSize);
    }
}

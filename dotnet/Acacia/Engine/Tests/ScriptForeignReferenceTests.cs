using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A reference implementation from another assembly is stored through a storage object: the
/// first store copies its fields into one, and reading the storage back gives the one foreign
/// object that belongs to it, created from the stored fields when there is none.
/// </summary>
public sealed class ScriptForeignReferenceTests
{
    static ScriptForeignReferenceTests() =>
        ScriptReferenceRuntime.RegisterForeignReference<Foreign, Storage>(
            static () => new Foreign(),
            static () => new Storage(),
            static (foreign, storage) => { storage.Power = foreign.Power; },
            static (storage, foreign) => { foreign.Power = storage.Power; });

    [Fact]
    public void Storing_a_foreign_object_copies_its_fields_into_one_storage()
    {
        var foreign = new Foreign { Power = 7 };

        Storage storage = Assert.IsType<Storage>(ScriptReferenceRuntime.StoredReferenceValue(foreign));
        foreign.Power = 9;

        Assert.Equal(7, storage.Power);
        Assert.Same(storage, ScriptReferenceRuntime.StoredReferenceValue(foreign));
        Assert.Same(foreign, ScriptReferenceRuntime.ReadReferenceValue(storage));
    }

    [Fact]
    public void Reading_a_loaded_storage_creates_its_foreign_object_once()
    {
        var storage = new Storage { Power = 4 };

        Foreign foreign = Assert.IsType<Foreign>(ScriptReferenceRuntime.ReadReferenceValue(storage));

        Assert.Equal(4, foreign.Power);
        Assert.Same(foreign, ScriptReferenceRuntime.ReadReferenceValue(storage));
        Assert.Same(storage, ScriptReferenceRuntime.StoredReferenceValue(foreign));
    }

    [Fact]
    public void Values_without_a_registered_storage_pass_through()
    {
        var plain = new object();
        var storage = new Storage();

        Assert.Same(plain, ScriptReferenceRuntime.StoredReferenceValue(plain));
        Assert.Same(plain, ScriptReferenceRuntime.ReadReferenceValue(plain));
        Assert.Null(ScriptReferenceRuntime.StoredReferenceValue(null));
        Assert.Null(ScriptReferenceRuntime.ReadReferenceValue(null));
        Assert.Same(storage, ScriptReferenceRuntime.StoredReferenceValue(storage));
    }

    [Fact]
    public void A_storage_the_weaver_did_not_process_is_rejected()
    {
        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.RegisterForeignReference<Foreign, Foreign>(
                static () => new Foreign(),
                static () => new Foreign(),
                static (_, _) => { },
                static (_, _) => { }));

        Assert.Contains(typeof(Foreign).FullName!, error.Message, StringComparison.Ordinal);
    }

    private sealed class Foreign
    {
        public int Power;
    }

    private sealed class Storage : IAcaciaReferenceObject
    {
        public int Power;

        public ulong AcaciaReferenceTypeId => 0xA6C3_0000_0000_0001;

        public ulong AcaciaReferenceLayoutId => 0xA6C3_0000_0000_00FF;

        public ReferenceAttachment AcaciaReferenceAttachment => default;

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer)
        {
        }

        public void ClearAcaciaReferenceScratch()
        {
        }

        public void BindAcaciaReference(ulong entityBits, ulong tableOwnerId, ulong referenceId, ulong typeId, ulong layoutId)
        {
        }

        public void InvalidateAcaciaReference(ulong entityBits, ulong tableOwnerId, ulong referenceId, ulong typeId, ulong layoutId)
        {
        }
    }
}

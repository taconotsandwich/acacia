using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A reference implementation from another assembly is stored through a storage object linked
/// to it: every store, and the end of a callback for an attached storage, copies into the
/// storage the fields changed since the last copy, and reading the storage back gives the one
/// foreign object linked to it, created from the stored fields when there is none.
/// The tests run alone: the end of any callback copies into every attached storage. Each test
/// registers the storage again, as a reload clears every registration.
/// </summary>
[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class ScriptForeignReferenceTests
{
    private static readonly ReferenceAttachment Attached = default(ReferenceAttachment).Bind(1, 1, 1, 1, 1);

    public ScriptForeignReferenceTests() => Register(static () => new Storage());

    private static void Register<TStorage>(Func<TStorage> createStorage)
        where TStorage : Storage =>
        ScriptReferenceRuntime.RegisterForeignReference<Foreign, TStorage>(
            static () => new Foreign(),
            createStorage,
            static (foreign, storage, synced) =>
            {
                if (ScriptReferenceRuntime.ForeignBitsChanged(foreign.Power, synced.Power))
                {
                    synced.Power = foreign.Power;
                    storage.Power = foreign.Power;
                }
                if (ScriptReferenceRuntime.ForeignValueChanged(foreign.Label, synced.Label))
                {
                    synced.Label = foreign.Label;
                    storage.Label = foreign.Label;
                }
            },
            static (storage, foreign, synced) =>
            {
                foreign.Power = storage.Power;
                synced.Power = foreign.Power;
                foreign.Label = storage.Label;
                synced.Label = foreign.Label;
            });

    [Fact]
    public void Storing_a_foreign_object_copies_its_fields_into_one_storage()
    {
        var foreign = new Foreign { Power = 7, Label = "slash" };

        Storage storage = Assert.IsType<Storage>(ScriptReferenceRuntime.StoredReferenceValue(foreign));

        Assert.Equal((7f, "slash"), (storage.Power, storage.Label));
        Assert.Same(storage, ScriptReferenceRuntime.StoredReferenceValue(foreign));
        Assert.Same(foreign, ScriptReferenceRuntime.ReadReferenceValue(storage));
    }

    [Fact]
    public void A_change_after_the_first_store_reaches_the_storage_on_the_next_store()
    {
        var foreign = new Foreign { Power = 7 };
        Storage storage = Assert.IsType<Storage>(ScriptReferenceRuntime.StoredReferenceValue(foreign));

        foreign.Power = 9;

        Assert.Same(storage, ScriptReferenceRuntime.StoredReferenceValue(foreign));
        Assert.Equal(9f, storage.Power);
    }

    [Fact]
    public void A_store_writes_only_the_fields_changed_since_the_last_copy()
    {
        var foreign = new Foreign { Label = "slash" };
        Storage storage = Assert.IsType<Storage>(ScriptReferenceRuntime.StoredReferenceValue(foreign));
        Assert.Equal((0, 1), (storage.PowerWrites, storage.LabelWrites));

        ScriptReferenceRuntime.StoredReferenceValue(foreign);
        Assert.Equal((0, 1), (storage.PowerWrites, storage.LabelWrites));

        foreign.Power = -0f;
        ScriptReferenceRuntime.StoredReferenceValue(foreign);
        Assert.Equal((1, 1), (storage.PowerWrites, storage.LabelWrites));
        Assert.True(float.IsNegative(storage.Power));
    }

    [Fact]
    public void The_end_of_a_callback_copies_changes_into_attached_storage()
    {
        var storage = new Storage { Power = 4, Label = "loaded", Attachment = Attached };
        Foreign foreign = Assert.IsType<Foreign>(ScriptReferenceRuntime.ReadReferenceValue(storage));
        Assert.Equal((4f, "loaded"), (foreign.Power, foreign.Label));

        foreign.Power = 5;
        ScriptOwnerCache.BeginImplicitWriteBatch();
        ScriptOwnerCache.BeginImplicitWriteBatch();
        ScriptOwnerCache.EndImplicitWriteBatch();
        Assert.Equal(4f, storage.Power);
        ScriptOwnerCache.EndImplicitWriteBatch();

        Assert.Equal((5f, "loaded"), (storage.Power, storage.Label));
        Assert.Equal((2, 1), (storage.PowerWrites, storage.LabelWrites));
    }

    [Fact]
    public void A_copy_that_fails_at_the_end_of_a_callback_discards_its_batch_once()
    {
        var storage = new Storage { Attachment = Attached };
        Foreign foreign = Assert.IsType<Foreign>(ScriptReferenceRuntime.ReadReferenceValue(storage));
        storage.FailWrites = true;

        foreign.Power = 3;
        ScriptOwnerCache.BeginImplicitWriteBatch();
        Assert.Throws<InvalidOperationException>(ScriptOwnerCache.EndImplicitWriteBatch);
        Assert.False(ScriptOwnerCache.ImplicitWriteBatchAllocatedForTests);

        storage.FailWrites = false;
        ScriptOwnerCache.BeginImplicitWriteBatch();
        ScriptOwnerCache.EndImplicitWriteBatch();
        Assert.Equal(0f, storage.Power);

        foreign.Power = 4;
        ScriptOwnerCache.BeginImplicitWriteBatch();
        ScriptOwnerCache.EndImplicitWriteBatch();
        Assert.Equal(4f, storage.Power);
    }

    [Fact]
    public void The_end_of_a_callback_leaves_detached_storage_to_its_store()
    {
        var foreign = new Foreign { Power = 7 };
        Storage storage = Assert.IsType<Storage>(ScriptReferenceRuntime.StoredReferenceValue(foreign));

        foreign.Power = 9;
        ScriptOwnerCache.BeginImplicitWriteBatch();
        ScriptOwnerCache.EndImplicitWriteBatch();

        Assert.Equal(7f, storage.Power);
        Assert.Same(storage, ScriptReferenceRuntime.StoredReferenceValue(foreign));
        Assert.Equal(9f, storage.Power);
    }

    [Fact]
    public void An_identity_lookup_links_the_storage_without_copying()
    {
        var foreign = new Foreign { Power = 7, Label = "slash" };

        Storage storage = Assert.IsType<Storage>(ScriptReferenceRuntime.StoredReferenceIdentity(foreign));

        Assert.Equal((0, 0), (storage.PowerWrites, storage.LabelWrites));
        Assert.Same(storage, ScriptReferenceRuntime.StoredReferenceIdentity(foreign));
        Assert.Same(storage, ScriptReferenceRuntime.StoredReferenceValue(foreign));
        Assert.Equal((7f, "slash"), (storage.Power, storage.Label));
    }

    [Fact]
    public void Reading_a_loaded_storage_creates_its_foreign_object_once()
    {
        var storage = new Storage { Power = 4 };

        Foreign foreign = Assert.IsType<Foreign>(ScriptReferenceRuntime.ReadReferenceValue(storage));

        Assert.Equal(4f, foreign.Power);
        Assert.Same(foreign, ScriptReferenceRuntime.ReadReferenceValue(storage));
        Assert.Same(storage, ScriptReferenceRuntime.StoredReferenceValue(foreign));
        Assert.Equal(1, storage.PowerWrites);
    }

    [Fact]
    public void A_reload_replaces_the_storage_registered_for_a_foreign_type()
    {
        var foreign = new Foreign { Power = 7 };
        Storage unloaded = Assert.IsType<Storage>(ScriptReferenceRuntime.StoredReferenceValue(foreign));
        unloaded.Attachment = Attached;
        try
        {
            ScriptReferenceRuntime.ResetForReload();
            Register(static () => new ReloadedStorage());

            foreign.Power = 9;
            ScriptOwnerCache.BeginImplicitWriteBatch();
            ScriptOwnerCache.EndImplicitWriteBatch();
            Assert.Equal(7f, unloaded.Power);

            ReloadedStorage reloaded = Assert.IsType<ReloadedStorage>(
                ScriptReferenceRuntime.StoredReferenceValue(foreign));
            Assert.Equal(9f, reloaded.Power);
            Assert.Same(foreign, ScriptReferenceRuntime.ReadReferenceValue(reloaded));
            Assert.Same(unloaded, ScriptReferenceRuntime.ReadReferenceValue(unloaded));
        }
        finally
        {
            ScriptReferenceRuntime.ResetForTests();
        }
    }

    [Fact]
    public void Values_without_a_registered_storage_pass_through()
    {
        var plain = new object();
        var storage = new Storage();

        Assert.Same(plain, ScriptReferenceRuntime.StoredReferenceValue(plain));
        Assert.Same(plain, ScriptReferenceRuntime.StoredReferenceIdentity(plain));
        Assert.Same(plain, ScriptReferenceRuntime.ReadReferenceValue(plain));
        Assert.Null(ScriptReferenceRuntime.StoredReferenceValue(null));
        Assert.Null(ScriptReferenceRuntime.StoredReferenceIdentity(null));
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
                static (_, _, _) => { },
                static (_, _, _) => { }));

        Assert.Contains(typeof(Foreign).FullName!, error.Message, StringComparison.Ordinal);
    }

    private sealed class Foreign
    {
        public float Power;
        public string? Label;
    }

    /// <summary>Stands in for a woven storage, counting the writes to each field.</summary>
    private class Storage : IAcaciaReferenceObject
    {
        private float _power;
        private string? _label;

        public ReferenceAttachment Attachment;

        public bool FailWrites;

        public int PowerWrites { get; private set; }

        public int LabelWrites { get; private set; }

        public float Power
        {
            get => _power;
            set
            {
                if (FailWrites)
                    throw new InvalidOperationException("The storage refused the write.");
                _power = value;
                PowerWrites++;
            }
        }

        public string? Label
        {
            get => _label;
            set
            {
                _label = value;
                LabelWrites++;
            }
        }

        public ulong AcaciaReferenceTypeId => 0xA6C3_0000_0000_0001;

        public ulong AcaciaReferenceLayoutId => 0xA6C3_0000_0000_00FF;

        public ReferenceAttachment AcaciaReferenceAttachment => Attachment;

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

    /// <summary>Stands in for the storage a reloaded consumer generates for the same foreign type.</summary>
    private sealed class ReloadedStorage : Storage;
}

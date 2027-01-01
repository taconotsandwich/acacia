using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Every assembly that uses a reference implementation registers its factory, so one type can
/// be registered once per consumer: the same implementation again is accepted, another type under
/// the same type id is not.
/// </summary>
public sealed class ScriptReferenceFactoryRegistrationTests
{
    [Fact]
    public void Reregistering_the_same_implementation_from_another_assembly_keeps_the_first()
    {
        const ulong typeId = 0xA6C2_0000_0000_0001;
        const string typeName = "Acacia.Engine.Tests.FirstStub";
        ScriptReferenceRuntime.RegisterFactory<FirstStub>(typeId, FirstStub.Layout, typeName, static () =>
            new FirstStub(typeId)
        );
        int registered = ScriptReferenceRuntime.RegisteredFactoryCount;

        ScriptReferenceRuntime.RegisterFactory<FirstStub>(typeId, FirstStub.Layout, typeName, () =>
            new FirstStub(typeId)
        );

        Assert.Equal(registered, ScriptReferenceRuntime.RegisteredFactoryCount);
        ReferenceFactoryResult created = ScriptReferenceRuntime.Create(typeId, typeName);
        Assert.IsType<FirstStub>(created.Reference);
    }

    [Fact]
    public void Registering_another_implementation_under_a_registered_type_id_names_both()
    {
        const ulong typeId = 0xA6C2_0000_0000_0002;
        const string typeName = "Acacia.Engine.Tests.SharedName";
        ScriptReferenceRuntime.RegisterFactory<FirstStub>(typeId, FirstStub.Layout, typeName, static () =>
            new FirstStub(typeId)
        );

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.RegisterFactory<SecondStub>(typeId, FirstStub.Layout, typeName, static () =>
                new SecondStub(typeId)
            )
        );

        Assert.Contains(typeof(FirstStub).FullName!, error.Message, StringComparison.Ordinal);
        Assert.Contains(typeof(SecondStub).FullName!, error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Reregistering_the_same_implementation_with_another_layout_is_rejected()
    {
        const ulong typeId = 0xA6C2_0000_0000_0003;
        const string typeName = "Acacia.Engine.Tests.Relaid";
        ScriptReferenceRuntime.RegisterFactory<FirstStub>(typeId, FirstStub.Layout, typeName, static () =>
            new FirstStub(typeId)
        );

        Assert.Throws<InvalidOperationException>(() =>
            ScriptReferenceRuntime.RegisterFactory<FirstStub>(typeId, FirstStub.Layout + 1, typeName, static () =>
                new FirstStub(typeId)
            )
        );
    }

    private abstract class StubReference : IAcaciaReferenceObject
    {
        internal const ulong Layout = 0xA6C2_0000_0000_00FF;

        protected StubReference(ulong typeId) => AcaciaReferenceTypeId = new ReferenceTypeId(typeId);

        public ReferenceTypeId AcaciaReferenceTypeId { get; }

        public ReferenceLayoutId AcaciaReferenceLayoutId => new(Layout);

        public ReferenceAttachment AcaciaReferenceAttachment => default;

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer) { }

        public void ClearAcaciaReferenceScratch() { }

        public void BindAcaciaReference(
            Entity entity,
            ReferenceTableOwnerId tableOwnerId,
            ReferenceId referenceId,
            ReferenceTypeId typeId,
            ReferenceLayoutId layoutId
        ) { }

        public void InvalidateAcaciaReference(
            Entity entity,
            ReferenceTableOwnerId tableOwnerId,
            ReferenceId referenceId,
            ReferenceTypeId typeId,
            ReferenceLayoutId layoutId
        ) { }
    }

    private sealed class FirstStub(ulong typeId) : StubReference(typeId);

    private sealed class SecondStub(ulong typeId) : StubReference(typeId);
}

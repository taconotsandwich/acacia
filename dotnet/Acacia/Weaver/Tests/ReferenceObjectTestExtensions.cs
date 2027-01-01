using System.Runtime.CompilerServices;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;

namespace Acacia.Weaver.Tests;

internal static class ReferenceObjectTestExtensions
{
    internal static void BindOneToFive(this IAcaciaReferenceObject reference) =>
        reference.BindAcaciaReference(
            Unsafe.BitCast<ulong, Entity>(1),
            new ReferenceTableOwnerId(2),
            new ReferenceId(3),
            new ReferenceTypeId(4),
            new ReferenceLayoutId(5)
        );

    internal static void InvalidateOneToFive(this IAcaciaReferenceObject reference) =>
        reference.InvalidateAcaciaReference(
            Unsafe.BitCast<ulong, Entity>(1),
            new ReferenceTableOwnerId(2),
            new ReferenceId(3),
            new ReferenceTypeId(4),
            new ReferenceLayoutId(5)
        );
}

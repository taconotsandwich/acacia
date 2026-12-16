using System.Text;
using Acacia.Weaver.ShippedMetadata;
using Xunit;

namespace Acacia.Weaver.Tests;

/// <summary>
/// Every assembly that stores a reference implementation from another assembly describes it,
/// so the merge sees one type from several consumers: equal descriptions are one type.
/// </summary>
public sealed partial class ShippedMetadataTests
{
    private const string ForeignReferenceName = "Library.Foreign";
    private const ulong ForeignReferenceId = 0x51;

    [Fact]
    public void Merge_keeps_one_reference_type_that_two_consumers_store()
    {
        ShippedMetadataArtifacts artifacts = ShippedMetadataCompiler.Merge([
            ForeignReferenceConsumer("Consumer.A", ForeignReferenceType(0x77, [7])),
            ForeignReferenceConsumer("Consumer.B", ForeignReferenceType(0x77, [7])),
        ]);

        ShippedMetadataTypeFingerprint stored = Assert.Single(artifacts.TypeFingerprints);
        Assert.Equal(ForeignReferenceName, stored.FullName);
        Assert.True(stored.IsReferenceType);
    }

    [Fact]
    public void Merge_rejects_a_reference_type_that_two_consumers_describe_differently()
    {
        WeaverException error = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Merge([
                ForeignReferenceConsumer("Consumer.A", ForeignReferenceType(0x77, [7])),
                ForeignReferenceConsumer("Consumer.B", ForeignReferenceType(0x78, [8])),
            ])
        );

        Assert.Contains(ForeignReferenceName, error.Message, StringComparison.Ordinal);
        Assert.Contains("differing layouts", error.Message, StringComparison.Ordinal);
    }

    private static CanonicalTypeMetadata ForeignReferenceType(ulong fingerprint, byte[] signature) =>
        new(
            ForeignReferenceName,
            ForeignReferenceId,
            [],
            [],
            [],
            new CanonicalStructLayout(0, 1, []),
            fingerprint,
            0,
            signature,
            string.Empty,
            new Dictionary<string, uint>(StringComparer.Ordinal),
            true
        );

    private static ShippedAssemblyMetadata ForeignReferenceConsumer(
        string assemblyIdentity,
        CanonicalTypeMetadata stored
    ) =>
        new(
            assemblyIdentity,
            Guid.NewGuid(),
            System.Security.Cryptography.SHA256.HashData(Encoding.UTF8.GetBytes(assemblyIdentity)),
            assemblyIdentity + ".dll",
            new CanonicalAssemblyMetadata(
                [],
                [stored],
                [
                    new CanonicalReferenceContract(
                        "Library.IAbility",
                        [new CanonicalReferenceImplementer(ForeignReferenceName, ForeignReferenceId)]
                    ),
                ]
            ),
            EmptyBehaviorManifest,
            EmptyDataManifest,
            EmptyDescriptorManifest,
            EmptyBehaviorTaskManifest
        );
}

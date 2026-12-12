using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ScriptTransactionDigestTests
{
    [Fact]
    public void Canonical_transaction_digests_match_the_Rust_frozen_vector()
    {
        const ulong tableOwnerId = 0x0102_0304_0506_0708;
        ScriptAdoptionIdentityRecord[] adoptions =
        [
            new(
                1,
                tableOwnerId,
                0x1112_1314_1516_1718,
                0x2122_2324_2526_2728,
                0x3132_3334_3536_3738),
            new(
                2,
                tableOwnerId,
                0x4142_4344_4546_4748,
                0x5152_5354_5556_5758,
                0x6162_6364_6566_6768),
        ];
        ScriptRetirementIdentityRecord[] retirements =
        [
            new(
                tableOwnerId,
                0x7172_7374_7576_7778,
                0x8182_8384_8586_8788,
                0x9192_9394_9596_9798,
                0xa1a2_a3a4_a5a6_a7a8,
                ScriptRetirementReason.Reload),
        ];
        KeyValuePair<string, ReadOnlyMemory<byte>>[] dynamicFields =
        [
            new("z", new byte[] { 0xff }),
            new("alpha", new byte[] { 0x01, 0x02 }),
        ];

        ScriptDigest128 plan = ScriptTransactionDigests.Plan(
            tableOwnerId,
            new byte[] { 0xaa, 0xbb, 0xcc },
            dynamicFields,
            adoptions,
            retirements);
        Assert.Equal(0xd4bf_6910_768c_daf4UL, plan.Low);
        Assert.Equal(0x9ebe_d42f_83d3_46fbUL, plan.High);

        ScriptDigest128 acknowledgement =
            ScriptTransactionDigests.RetirementAcknowledgement(plan, retirements);
        Assert.Equal(0x208c_bd25_fbc6_88afUL, acknowledgement.Low);
        Assert.Equal(0x4025_a5a6_664d_0c82UL, acknowledgement.High);

        Assert.Equal(
            0xd62c_7e6d_a7ed_9715UL,
            ScriptTransactionDigests.Terminal(
                plan,
                0x0101_0101_0101_0101,
                0x0202_0202_0202_0202,
                0x0303_0303_0303_0303,
                tableOwnerId,
                2,
                1));
    }
}

using Acacia.Engine;
using Acacia.Engine.Audio;
using Acacia.Testing;

public sealed class ManagedBankMaterial
{
    [AcaciaTest(Fixture = "assets/worlds/audio.acacia", MaxFrames = 120,
        Tags = new[] { "audio", "abi" })]
    public async Task BankHoldsASurfaceMaterial(TestContext test)
    {
        using var material = Assets.Load(Assets.Resolve<AudioSurfaceMaterialAsset>("project://assets/audio/bank_material.acaciadata"));
        AudioSurfaceMaterialAsset source = await material.Ready;
        AudioBank bank = AudioBanks.Create("managed-material");
        try {
            bank.Insert("wall", source);
            Expect.Equal(AudioBankAssetKind.SurfaceMaterial, bank.AssetKind("wall"));
            using var held = bank.Asset<AudioSurfaceMaterialAsset>("wall");
            Expect.Equal(source.Id, held.AssetRef.Id);
            AudioBankAssetInspection listed = AudioInspection.Capture().BankAssets
                .Single(asset => asset.Bank == bank.Value && asset.Name == "wall");
            Expect.Equal(AudioBankAssetKind.SurfaceMaterial, listed.Kind);
            Expect.Equal(source.Id, listed.Id);
            test.Observe("bank_material", new Dictionary<string, object?> {
                ["kind_read"] = true, ["identity_kept"] = true, ["inspected"] = true,
            });
        }
        finally {
            bank.Unload();
        }
    }
}

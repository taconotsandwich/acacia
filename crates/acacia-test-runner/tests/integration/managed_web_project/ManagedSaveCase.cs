using Acacia.Engine.Persistence;
using Acacia.Testing;

public sealed class ManagedSaveCase
{
    [AcaciaTest(
        Fixture = "assets/worlds/counter.acacia",
        MaxFrames = 60,
        TimeoutMilliseconds = 120000,
        Tags = new[] { "managed", "web" }
    )]
    public async Task WritesSavesAndOptions(TestContext test)
    {
        await SaveSystem.WriteAsync("slot_0", new ManagedProgress { Level = 7 });
        SaveReadResult<ManagedProgress>? saved = await SaveSystem.ReadAsync<ManagedProgress>("slot_0");
        Expect.IsTrue(saved is not null);
        Expect.Equal(7, saved!.Data.Level);
        test.Observe("saved_level", saved.Data.Level);

        ManagedVolume volume = Options.Get<ManagedVolume>();
        volume.Percent = 35;
        await Options.Save(volume);
        test.Observe("saved_volume", Options.Get<ManagedVolume>().Percent);
    }
}

[Serializable]
public sealed class ManagedProgress
{
    public int Level;
}

[Options]
[Serializable]
public sealed class ManagedVolume
{
    public int Percent = 80;
}

using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Acacia.Engine.Zones;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class ZoneOverrideRuntimeTests
{
    internal static void WithTestWorld(Action action)
    {
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            action();
        }
        finally
        {
            ZoneDeclarations.ClearDeclarations();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    /// <summary>
    /// The zone profile document the asset pipeline bakes from an authored profile holding
    /// <paramref name="blocks"/>.
    /// </summary>
    internal static byte[] ProfileDocument(params Dictionary<string, object>[] blocks) =>
        BinaryValueWriter.EncodeTable(
            new Dictionary<string, object>
            {
                ["type"] = ZoneProfileAsset.TypeName,
                ["overrides"] = blocks.Cast<object>().ToArray(),
            }
        );

    /// <summary>
    /// A profile block for <paramref name="typeName"/> that overrides each named field with its document value.
    /// </summary>
    internal static Dictionary<string, object> ProfileBlock(
        string typeName,
        params (string Name, object Value)[] fields
    ) =>
        new()
        {
            ["type_name"] = typeName,
            ["fields"] = fields
                .Select(field =>
                    (object)
                        new Dictionary<string, object>
                        {
                            ["name"] = field.Name,
                            ["overrides"] = true,
                            ["value"] = field.Value,
                        }
                )
                .ToArray(),
        };

    /// <summary>The profile block an authored profile holds for <paramref name="value"/>.</summary>
    internal static Dictionary<string, object> ProfileBlock<T>(ZoneType<T> type, T value)
    {
        SettingBlock block = type.Encode(value);
        return new()
        {
            ["type_name"] = block.Schema.TypeName,
            ["fields"] = block
                .Schema.Fields.Select(field =>
                {
                    var setting = block.Get(field.Name);
                    return (object)
                        new Dictionary<string, object>
                        {
                            ["name"] = field.Name,
                            ["overrides"] = setting.Overrides,
                            ["value"] = setting.Value.WireValue,
                        };
                })
                .ToArray(),
        };
    }

    /// <summary>
    /// Load <paramref name="document"/> into the test world's asset server as an authored profile asset, and
    /// return the handle that keeps it loaded. Throws, with the native error, when the document does not load.
    /// </summary>
    internal static unsafe AssetHandle<ZoneProfileAsset> LoadProfile(byte[] document)
    {
        byte* id = stackalloc byte[16];
        fixed (byte* bytes = document)
        {
            if (NativeTestFixtures.acacia_test_world_load_zone_profile((nint)bytes, document.Length, (nint)id) == 0)
                throw new InvalidOperationException(NativeErrors.Describe("The fixture zone profile did not load."));
        }
        var handle = Assets.Load(
            AssetRef<ZoneProfileAsset>.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(id, 16)))
        );
        Assert.True(handle.IsLoaded, handle.Error);
        return handle;
    }

    /// <summary>
    /// Assert that <paramref name="document"/> loads without the invalid value it holds for
    /// <paramref name="field"/>.
    /// </summary>
    internal static void AssertProfileDrops<T>(byte[] document, ZoneType<T> type, string field)
        where T : struct, IZoneOverride
    {
        using AssetHandle<ZoneProfileAsset> handle = LoadProfile(document);
        T value = Assert.IsType<T>(handle.Asset.Get(type));
        Assert.False(type.Encode(value).Get(field).Overrides);
    }
}

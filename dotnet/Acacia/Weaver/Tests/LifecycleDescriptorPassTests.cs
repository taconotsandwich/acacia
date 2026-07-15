using Acacia.Weaver.Passes;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed class LifecycleDescriptorPassTests
{
    [Fact]
    public void Import_weave_emits_per_callback_descriptors_from_final_il()
    {
        string assembly = LifecycleDescriptorFixtureBuilder.Stage();
        try
        {
            WeaveResult result = Weaver.Run(new WeaveOptions(
                assembly,
                LifecycleDescriptorFixtureBuilder.ReferencePaths,
                Import: true));

            Assert.Equal(
                new[] { "import-facade", "lifecycle-descriptors", "marker" },
                result.AppliedPasses);
            IReadOnlyList<EmittedLifecycleDescriptor> descriptors =
                LifecycleDescriptorFixtureBuilder.ReadDescriptors(assembly);

            ulong pure = LifecycleDescriptorFixtureBuilder.TypeId("PureScript");
            EmittedLifecycleDescriptor[] pureDescriptors = descriptors
                .Where(descriptor => descriptor.TypeId == pure)
                .OrderBy(descriptor => descriptor.CallbackBit)
                .ToArray();
            Assert.Equal(8, pureDescriptors.Length);
            Assert.All(pureDescriptors, descriptor =>
            {
                Assert.Equal((byte)LifecycleAccessMode.Declared, descriptor.AccessMode);
                Assert.True(descriptor.HasManagedStateDomain);
            });

            ulong opaque = LifecycleDescriptorFixtureBuilder.TypeId("OpaqueScript");
            EmittedLifecycleDescriptor[] opaqueDescriptors = descriptors
                .Where(descriptor => descriptor.TypeId == opaque)
                .OrderBy(descriptor => descriptor.CallbackBit)
                .ToArray();
            Assert.Equal(8, opaqueDescriptors.Length);
            Assert.All(opaqueDescriptors, descriptor =>
            {
                Assert.Equal((byte)LifecycleAccessMode.WorldExclusive, descriptor.AccessMode);
                Assert.False(descriptor.HasManagedStateDomain);
            });
        }
        finally
        {
            Directory.Delete(Path.GetDirectoryName(assembly)!, recursive: true);
        }
    }

    [Theory]
    [InlineData("AsyncScript")]
    [InlineData("IteratorScript")]
    [InlineData("ForeignFieldScript")]
    public void Opaque_managed_paths_fail_closed(string scriptName)
    {
        string assembly = LifecycleDescriptorFixtureBuilder.Stage();
        try
        {
            Weaver.Run(new WeaveOptions(
                assembly,
                LifecycleDescriptorFixtureBuilder.ReferencePaths,
                Import: true));
            EmittedLifecycleDescriptor descriptor =
                LifecycleDescriptorFixtureBuilder.ReadDescriptors(assembly)
                    .Single(candidate => candidate.TypeId ==
                        LifecycleDescriptorFixtureBuilder.TypeId(scriptName));

            Assert.Equal((byte)LifecycleAccessMode.WorldExclusive, descriptor.AccessMode);
            Assert.False(descriptor.HasManagedStateDomain);
        }
        finally
        {
            Directory.Delete(Path.GetDirectoryName(assembly)!, recursive: true);
        }
    }
}

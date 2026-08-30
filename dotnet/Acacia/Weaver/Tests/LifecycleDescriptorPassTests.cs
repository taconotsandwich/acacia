using Acacia.Weaver.Passes;
using Mono.Cecil;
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
            Assert.Equal(11, pureDescriptors.Length);
            Assert.All(pureDescriptors.Take(6), descriptor =>
            {
                Assert.Equal((byte)LifecycleAccessMode.Declared, descriptor.AccessMode);
                Assert.True(descriptor.HasManagedStateDomain);
            });
            Assert.All(pureDescriptors.Skip(6), descriptor =>
            {
                Assert.Equal((byte)LifecycleAccessMode.WorldExclusive, descriptor.AccessMode);
                Assert.False(descriptor.HasManagedStateDomain);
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

    [Fact]
    public void Array_element_opcodes_fail_closed()
    {
        string assembly = LifecycleDescriptorFixtureBuilder.Stage();
        try
        {
            Weaver.Run(new WeaveOptions(
                assembly,
                LifecycleDescriptorFixtureBuilder.ReferencePaths,
                Import: true));
            IReadOnlyList<EmittedLifecycleDescriptor> descriptors =
                LifecycleDescriptorFixtureBuilder.ReadDescriptors(assembly);

            foreach (string scriptName in LifecycleDescriptorFixtureBuilder.ArrayOpcodeScriptNames)
            {
                EmittedLifecycleDescriptor descriptor = descriptors.Single(candidate =>
                    candidate.TypeId == LifecycleDescriptorFixtureBuilder.TypeId(scriptName));
                Assert.Equal((byte)LifecycleAccessMode.WorldExclusive, descriptor.AccessMode);
                Assert.Empty(descriptor.ManagedStateTypeIds);
            }
        }
        finally
        {
            Directory.Delete(Path.GetDirectoryName(assembly)!, recursive: true);
        }
    }

    [Fact]
    public void Declared_descriptors_include_custom_base_state_keys()
    {
        string assembly = LifecycleDescriptorFixtureBuilder.Stage();
        try
        {
            Weaver.Run(new WeaveOptions(
                assembly,
                LifecycleDescriptorFixtureBuilder.ReferencePaths,
                Import: true));
            IReadOnlyList<EmittedLifecycleDescriptor> descriptors =
                LifecycleDescriptorFixtureBuilder.ReadDescriptors(assembly);
            ulong sharedBase = LifecycleDescriptorFixtureBuilder.TypeId("SharedBaseScript");

            foreach (string scriptName in new[] { "SharedLeftScript", "SharedRightScript" })
            {
                ulong script = LifecycleDescriptorFixtureBuilder.TypeId(scriptName);
                EmittedLifecycleDescriptor descriptor = descriptors.Single(candidate =>
                    candidate.TypeId == script);
                Assert.Equal((byte)LifecycleAccessMode.Declared, descriptor.AccessMode);
                Assert.Equal(new[] { script, sharedBase }, descriptor.ManagedStateTypeIds);
            }
        }
        finally
        {
            Directory.Delete(Path.GetDirectoryName(assembly)!, recursive: true);
        }
    }

    [Fact]
    public void Base_typed_virtual_receiver_fails_closed_for_sealed_script()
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
                        LifecycleDescriptorFixtureBuilder.TypeId(
                            "AmbiguousVirtualReceiverScript"));

            Assert.Equal((byte)LifecycleAccessMode.WorldExclusive, descriptor.AccessMode);
            Assert.Empty(descriptor.ManagedStateTypeIds);
        }
        finally
        {
            Directory.Delete(Path.GetDirectoryName(assembly)!, recursive: true);
        }
    }

    [Fact]
    public void Unresolved_script_hierarchy_fails_closed()
    {
        string assembly = LifecycleDescriptorFixtureBuilder.Stage();
        try
        {
            using var definition = AssemblyDefinition.ReadAssembly(assembly);
            ModuleDefinition module = definition.MainModule;
            TypeDefinition script = module.GetType(
                "Acacia.Weaver.LifecycleFixtures.PureScript");
            var missingAssembly = new AssemblyNameReference(
                "Missing.ScriptBase",
                new Version(1, 0));
            module.AssemblyReferences.Add(missingAssembly);
            script.BaseType = new TypeReference(
                "Missing",
                "ScriptBase",
                module,
                missingAssembly);

            IReadOnlyList<LifecycleDescriptor> descriptors =
                LifecycleDescriptorAnalysis.AnalyzeScript(module, script);

            Assert.Equal(11, descriptors.Count);
            Assert.All(descriptors, descriptor =>
                Assert.Equal(LifecycleAccessMode.WorldExclusive, descriptor.AccessMode));
        }
        finally
        {
            Directory.Delete(Path.GetDirectoryName(assembly)!, recursive: true);
        }
    }
}

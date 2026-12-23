using System.Runtime.Loader;
using Acacia.Engine.Physics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Zones;
using Acacia.Shared;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    /// <summary>
    /// A field whose type is an engine mask is woven as a uint field: the weave takes the
    /// uint tag for it, the woven field reads back the mask written to it, and capture
    /// stores the mask's uint. A generic field closed over a mask also takes the boxed path
    /// a uint takes there.
    /// </summary>
    [Fact]
    public void Engine_mask_fields_are_woven_and_stored_as_their_uint()
    {
        object[] masks =
        {
            new RenderLayerMask(0x8000_0005u),
            new PhysicsLayerMask(6u),
            new ZoneLayerMask(uint.MaxValue),
        };
        string manifest = WithCanonicalScriptTypeId(
            GenericReferenceManifest(
                masks.Select(mask => (mask.GetType().FullName!, ScriptFieldTagContract.U32, 4, 4)).ToArray()
            ),
            ReferenceScriptType
        );
        string dll = StageAggregateCompilerFixture(manifest);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        var loadContext = new AssemblyLoadContext(
            "acacia-mask-reference-" + Guid.NewGuid().ToString("N"),
            isCollectible: true
        );
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            Type open = loadContext
                .LoadFromAssemblyPath(dll)
                .GetType("Acacia.Weaver.TestFixtures.GenericReferencePayload`1", throwOnError: true)!;
            foreach (object mask in masks)
            {
                Type type = open.MakeGenericType(mask.GetType());
                object instance = Activator.CreateInstance(type)!;
                type.GetMethod("WriteValue")!.Invoke(instance, new[] { mask });
                Assert.Equal(mask, type.GetMethod("ReadValue")!.Invoke(instance, null));

                object captured = CaptureReferenceGraph(instance);
                Array nodes = (Array)captured.GetType().GetProperty("Nodes")!.GetValue(captured)!;
                object node = Assert.Single(nodes.Cast<object>());
                byte[] fixedBlob = (byte[])node.GetType().GetProperty("FixedBlob")!.GetValue(node)!;
                uint bits = (uint)mask.GetType().GetProperty("Value")!.GetValue(mask)!;
                Assert.Equal(bits, BitConverter.ToUInt32(fixedBlob, 0));
            }
        }
        finally
        {
            loadContext.Unload();
        }
    }
}

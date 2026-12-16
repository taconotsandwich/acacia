using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.Loader;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A generated property track in a gameplay assembly lives as long as its play session: loading
/// the collectible gameplay context registers it, leaving play mode drops it, and the timeline
/// registries keep nothing that holds the unloaded context alive. An editor plugin load of the
/// same assembly registers nothing.
/// </summary>
public sealed class TimelinePropertyTrackUnloadTests : IDisposable
{
    private const string TrackName = "Game.CollectibleLampTrack";

    public TimelinePropertyTrackUnloadTests()
    {
        TimelineRegistry.ResetForPlayExit();
        DataBridge.ClearCache();
    }

    public void Dispose() => DataBridge.ClearCache();

    [Fact]
    public void GameplayTrack_RegistersOnLoadAndIsCollectedAfterLeavingPlayMode()
    {
        WeakReference[] contexts = PlaySession(CompileGameplayAssembly());

        for (int attempt = 0; attempt < 10 && contexts.Any(context => context.IsAlive); attempt++)
        {
            GC.Collect();
            GC.WaitForPendingFinalizers();
            GC.Collect();
        }

        Assert.All(contexts, context => Assert.False(context.IsAlive));
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static WeakReference[] PlaySession(byte[] image)
    {
        var plugin = new AssemblyLoadContext("EditorPlugin", isCollectible: true);
        Load(plugin, image, editorPlugin: true);
        Assert.False(TimelineRegistry.TryResolveTrackType(TrackName, out _));

        var gameplay = new AssemblyLoadContext("GameplayScripts", isCollectible: true);
        Assembly assembly = Load(gameplay, image, editorPlugin: false);
        Assert.True(TimelineRegistry.TryResolveTrackType(TrackName, out TrackTypeId id));
        Assert.True(TimelineClipBuilderRegistry.IsRegistered(TrackName));
        Assert.Equal(id, Assert.Single(LoadTimeline().Tracks).TypeId);
        Assert.True(TimelineRegistry.TryCreate(id, out ITrackBinder? binder));
        Assert.Same(assembly, binder!.GetType().Assembly);

        // Leaving play mode resets these before the gameplay context unloads.
        TimelineRegistry.ResetForPlayExit();

        Assert.False(TimelineRegistry.TryResolveTrackType(TrackName, out _));
        Assert.False(TimelineRegistry.IsRegistered(id));
        Assert.False(TimelineClipBuilderRegistry.IsRegistered(TrackName));
        var error = Assert.Throws<FormatException>(() => LoadTimeline());
        Assert.Contains($"unknown track type '{TrackName}'", error.Message);

        plugin.Unload();
        gameplay.Unload();
        return new[] { new WeakReference(plugin), new WeakReference(gameplay) };
    }

    private static Assembly Load(AssemblyLoadContext context, byte[] image, bool editorPlugin)
    {
        using IDisposable? pluginScope = editorPlugin ? ScriptRuntime.EnterEditorPluginContext() : null;
        using var stream = new MemoryStream(image, writable: false);
        Assembly assembly = context.LoadFromStream(stream);
        RuntimeHelpers.RunModuleConstructor(assembly.ManifestModule.ModuleHandle);
        return assembly;
    }

    private static TimelineDefinition LoadTimeline()
    {
        AssetId id = TimelineAuthoredDocuments.Cache(TimelineAuthoredDocuments.OneKeyframe(TrackName, "1.0"));
        return Assert.IsType<TimelineAsset>(DataBridge.GetCached(id)).Timeline!;
    }

    private static byte[] CompileGameplayAssembly()
    {
        var result = AnimationPropertyGeneratorTests.GenerateSource(
            """
            using Acacia.Engine;
            using Acacia.Engine.Timeline;
            namespace Game;
            public class CollectibleLamp : AcaciaScript { public float Intensity { get; set; } }
            [AnimationProperty(typeof(CollectibleLamp), nameof(CollectibleLamp.Intensity))]
            public sealed partial class CollectibleLampTrack { }
            """,
            out Compilation compiled
        );
        Assert.Empty(result.Diagnostics);
        using var image = new MemoryStream();
        var emitted = compiled.Emit(image);
        Assert.True(emitted.Success, string.Join(System.Environment.NewLine, emitted.Diagnostics));
        return image.ToArray();
    }
}

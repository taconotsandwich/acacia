using System.Diagnostics.CodeAnalysis;
using Acacia.Engine.Curves;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Serialization;
using Acacia.Engine.Video;
using Acacia.Engine.Zones;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO
using Acacia.Engine.Audio;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED
using Acacia.Engine.Animation;
#elif ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION2D || ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION3D
using Acacia.Engine.Animation;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION2D
using Acacia.Engine.Animation2D;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION3D
using Acacia.Engine.Animation3D;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_COMPUTE
using Acacia.Engine.Rendering;
#elif ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
using Acacia.Engine.Rendering;
#elif ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
using Acacia.Engine.Rendering;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_COMPUTE
using Acacia.Engine.Compute;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
using Acacia.Engine.Rendering2D;
#endif

namespace Acacia.Engine;

/// <summary>Provides static methods for loading and managing assets.</summary>
public static partial class Assets
{
    static Assets()
    {
        RegisterDataAssetType<AcaciaDataAsset>("acacia.asset.data");
        RegisterLoader(new NodeAssetLoader());
        RegisterCatalogType<NodeAsset>("acacia.node.nodeasset");
        RegisterAssetServerAsset<BytesAsset>("acacia.loader.bytes", static (id, handle) => new BytesAsset(id, handle));
        RegisterAssetServerAsset<FloatCurveAsset>("acacia.curve.floatcurve", static (id, handle) =>
            new FloatCurveAsset(id, handle)
        );
        RegisterAssetServerAsset<ZoneProfileAsset>(ZoneProfileAsset.TypeName, static (id, handle) =>
            new ZoneProfileAsset(id, handle)
        );
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_UI
        RegisterCatalogType<UI.CascadingStyleSheetsAsset>("acacia.uicore.cascadingstylesheets");
#endif
        RegisterAssetServerAsset<TextAsset>("acacia.loader.text", static (id, handle) => new TextAsset(id, handle));
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_COMPUTE
        RegisterAssetServerAsset<ShaderAsset>("acacia.shader.shader", static (id, handle) =>
            new ShaderAsset(id, handle)
        );
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
        RegisterAssetServerAsset<TextureAsset>("acacia.image.texture", static (id, handle) =>
            new TextureAsset(id, handle)
        );
        RegisterAssetServerAsset<FontAsset>("acacia.text.font", static (id, handle) => new FontAsset(id, handle));
        RegisterCatalogType<MaterialInstanceAsset>("acacia.material.materialinstance");
        RegisterCatalogType<RenderTextureAsset>("acacia.render.rendertexture");
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
        RegisterAssetServerAsset<Lighting3D.LightmapDataAsset>("acacia.light3d.lightmapdata", static (id, handle) =>
            new Lighting3D.LightmapDataAsset(id, handle)
        );
        RegisterAssetServerAsset<Lighting3D.ProbeVolumeDataAsset>(
            "acacia.light3d.probevolumedata",
            static (id, handle) => new Lighting3D.ProbeVolumeDataAsset(id, handle)
        );
        RegisterAssetServerAsset<Lighting3D.ReflectionProbeDataAsset>(
            "acacia.light3d.reflectionprobedata",
            static (id, handle) => new Lighting3D.ReflectionProbeDataAsset(id, handle)
        );
        RegisterAssetServerAsset<MeshAsset>("acacia.mesh.mesh", static (id, handle) => new MeshAsset(id, handle));
        RegisterAssetServerAsset<MaterialAsset>("Material", static (id, handle) => new MaterialAsset(id, handle));
        RegisterAssetServerAsset<DiffusionProfileAsset>("acacia.material.diffusionprofile", static (id, handle) =>
            new DiffusionProfileAsset(id, handle)
        );
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO
        RegisterAssetServerAsset<AudioClipAsset>("acacia.audio.audioclip", static (id, handle) =>
            new AudioClipAsset(id, handle)
        );
        RegisterAssetServerAsset<AudioEventAsset>("acacia.audio.audioevent", static (id, handle) =>
            new AudioEventAsset(id, handle)
        );
        RegisterAssetServerAsset<AudioSourceGraphDefinitionAsset>("acacia.audio.sourcegraph", static (id, handle) =>
            new AudioSourceGraphDefinitionAsset(id, handle)
        );
        RegisterAssetServerAsset<AudioSnapshotAsset>("acacia.audio.audiosnapshot", static (id, handle) =>
            new AudioSnapshotAsset(id, handle)
        );
        RegisterAssetServerAsset<AudioLanguageVariantsAsset>(
            "acacia.audio.audiolanguagevariants",
            static (id, handle) => new AudioLanguageVariantsAsset(id, handle)
        );
        RegisterAssetServerAsset<AudioSurfaceMaterialAsset>("acacia.audio.audiosurfacematerial", static (id, handle) =>
            new AudioSurfaceMaterialAsset(id, handle)
        );
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_VIDEO
        RegisterAssetServerAsset<VideoClipAsset>("acacia.video.videoclip", static (id, handle) =>
            new VideoClipAsset(id, handle)
        );
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED
        RegisterCatalogType<BoneMaskAsset>("acacia.animation3d.bonemask");
        RegisterCatalogType<ParameterLayoutAsset>("acacia.animation3d.parameterlayout");
#elif ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION2D || ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION3D
        RegisterCatalogType<BoneMaskAsset>("acacia.animation3d.bonemask");
        RegisterCatalogType<ParameterLayoutAsset>("acacia.animation3d.parameterlayout");
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION3D
        RegisterAssetServerAsset<AnimationGraph3DAsset>("acacia.animation3d.animationgraph", static (id, _) =>
            new AnimationGraph3DAsset(id)
        );
        RegisterCatalogType<Skeleton3DAsset>("acacia.animation3d.skeleton");
        RegisterCatalogType<MirrorMappingAsset>("acacia.animation3d.mirrormapping");
        RegisterCatalogType<MotionDatabaseAsset>("acacia.animation3d.motiondatabase");
        RegisterCatalogType<Skin3DAsset>("acacia.animation3d.skin");
        RegisterCatalogType<RetargetMapAsset>("acacia.animation3d.retargetmap");
        RegisterAssetServerAsset<AnimationClip3DAsset>("acacia.animation3d.animationclip3d", static (id, handle) =>
            new AnimationClip3DAsset(id, handle)
        );
        RegisterAssetServerAsset<Montage3DAsset>("acacia.animation3d.montage", static (id, handle) =>
            new Montage3DAsset(id, handle)
        );
        RegisterAssetServerAsset<MorphTargetDataAsset>("acacia.animation3d.morphtargetdata", static (id, handle) =>
            new MorphTargetDataAsset(id, handle)
        );
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
        RegisterAssetServerAsset<TextureAtlasAsset>("acacia.render2d.textureatlas", static (id, handle) =>
            new TextureAtlasAsset(id, handle)
        );
        RegisterAssetServerAsset<SpriteAsset>("acacia.render2d.sprite", static (id, handle) =>
            new SpriteAsset(id, handle)
        );
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION2D
        RegisterAssetServerAsset<SpriteAnimationClipAsset>(
            "acacia.animation2d.spriteanimationclip",
            static (id, handle) => new SpriteAnimationClipAsset(id, handle)
        );
        RegisterAssetServerAsset<Skeleton2DAsset>("acacia.animation2d.skeleton2d", static (id, handle) =>
            new Skeleton2DAsset(id, handle)
        );
        RegisterAssetServerAsset<Skin2DAsset>("acacia.animation2d.skin2d", static (id, handle) =>
            new Skin2DAsset(id, handle)
        );
        RegisterAssetServerAsset<AnimationClip2DAsset>("acacia.animation2d.animationclip2d", static (id, handle) =>
            new AnimationClip2DAsset(id, handle)
        );
        RegisterAssetServerAsset<AnimationGraph2DAsset>("acacia.animation2d.animationgraph", static (id, _) =>
            new AnimationGraph2DAsset(id)
        );
        RegisterAssetServerAsset<Montage2DAsset>("acacia.animation2d.montage", static (id, handle) =>
            new Montage2DAsset(id, handle)
        );
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN2D
        RegisterCatalogType<Terrain2D.ShapeProfileAsset>("acacia.terrain.shapeprofile");
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN3D
        RegisterCatalogType<Terrain3D.TerrainDataAsset>("acacia.terrain.terraindata");
        RegisterCatalogType<Terrain3D.TerrainTileDataAsset>("acacia.terrain.tiledata");
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP
        RegisterCatalogType<Tilemap2D.TilemapAnimationClipAsset>("acacia.tilemap.animationclip");
        RegisterCatalogType<Tilemap2D.TileData2DAsset>("acacia.tilemap.tiledata");
        RegisterCatalogType<Tilemap2D.Tileset2DAsset>("acacia.tilemap.tileset");
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP3D
        RegisterCatalogType<Tilemap3D.Tileset3DAsset>("acacia.tilemap.tileset3d");
        RegisterCatalogType<Tilemap3D.TileData3DAsset>("acacia.tilemap.tiledata3d");
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED||ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D||ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D
        RegisterCatalogType<Particles.ParticleEffectAsset>("acacia.vfx.particleeffect");
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_BEHAVIOR
        RegisterDataAssetType<Behavior.BehaviorGraphAsset>("acacia.behavior.behaviorgraph");
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TIMELINE
        RegisterDataAssetType<Timeline.TimelineAsset>(Timeline.TimelineAsset.AcaciaDataTypeName);
#endif
    }

    private static class AssetSlot<T>
        where T : Asset
    {
        internal static IAssetLoader<T>? Loader;
        internal static AssetServerAssetRegistration<T>? AssetServer;
        internal static bool IsDataAsset;
        internal static string? CatalogTypeName;
    }

    internal static void RegisterLoader<T>(IAssetLoader<T> loader)
        where T : Asset
    {
        AssetSlot<T>.Loader = loader;
    }

    internal static void UnregisterLoader<T>()
        where T : Asset
    {
        AssetSlot<T>.Loader = null;
    }

    internal static void RegisterDataAssetType<T>(string catalogTypeName)
        where T : Asset
    {
        RuntimeReferenceGuards.RequireName(catalogTypeName, nameof(catalogTypeName));
        AssetSlot<T>.IsDataAsset = true;
        AssetSlot<T>.CatalogTypeName = catalogTypeName;
    }

    private static void RegisterCatalogType<T>(string key)
        where T : Asset
    {
        RuntimeReferenceGuards.RequireName(key, nameof(key));
        AssetSlot<T>.CatalogTypeName = key;
    }

    /// <summary>
    /// Bind an asset wrapper type to the engine asset type it stands for.
    /// <paramref name="catalogTypeName"/> is that type's catalog id, the same
    /// string the engine stores in the catalog and reports for a loaded asset.
    /// <c>MaterialAsset</c> is the one exception: it stands for the material
    /// concept rather than a single engine type, so it is bound to the name
    /// <c>Material</c> and the engine matches it against every concrete material
    /// catalog id.
    /// </summary>
    private static void RegisterAssetServerAsset<T>(string catalogTypeName, Func<AssetId, ulong, T> factory)
        where T : Asset
    {
        ArgumentNullException.ThrowIfNull(factory);
        RegisterCatalogType<T>(catalogTypeName);
        AssetSlot<T>.AssetServer = new AssetServerAssetRegistration<T>(catalogTypeName, factory);
    }

    /// <summary>The registered catalog type name for <typeparamref name="T"/>, if any.</summary>
    internal static string? CatalogTypeName<T>()
        where T : Asset => AssetSlot<T>.CatalogTypeName;

    public static AssetHandle<T> Load<T>(AssetRef<T> asset)
        where T : Asset
    {
        if (asset.IsEmpty)
            return MissingHandle(asset, "No asset is assigned.");

        if (AssetSlot<T>.IsDataAsset)
            return LoadData(asset);

        if (AssetSlot<T>.Loader != null)
            return AssetSlot<T>.Loader.Load(asset);

        if (AssetSlot<T>.AssetServer != null)
            return LoadAssetServer(asset, AssetSlot<T>.AssetServer);

        return new AssetHandle<T>(
            asset,
            handle: 0,
            ownsHandle: false,
            state: () => AssetState.Failed,
            progress: () => 0f,
            error: () => "No asset loader is registered for this asset type."
        );
    }

    /// <summary>
    /// Return the cached managed data asset for <paramref name="asset"/> without
    /// allocating an owning native handle.
    /// </summary>
    internal static bool TryGetLoadedDataAsset<T>(AssetRef<T> asset, [NotNullWhen(true)] out T? value)
        where T : Asset
    {
        if (!asset.IsEmpty && AssetSlot<T>.IsDataAsset && DataBridge.GetCached(asset.Id) is T data)
        {
            value = data;
            return true;
        }
        value = null;
        return false;
    }

    /// <summary>
    /// Return a handle for <paramref name="asset"/> if it is already loaded as
    /// <typeparamref name="T"/>, without starting a load.
    /// </summary>
    /// <remarks>
    /// Works for every asset type: cached data assets, loaded node assets, and loaded
    /// AssetServer assets (including anonymous runtime assets). Returns <see langword="false"/>
    /// when the reference is empty, not loaded, still loading, failed, missing, or loaded as
    /// a different type.
    /// </remarks>
    public static bool TryGetLoaded<T>(AssetRef<T> asset, [NotNullWhen(true)] out AssetHandle<T>? handle)
        where T : Asset
    {
        handle = null;
        if (asset.IsEmpty)
            return false;

        if (AssetSlot<T>.IsDataAsset)
        {
            if (TryGetLoadedDataAsset(asset, out T? data))
            {
                handle = new AssetHandle<T>(
                    asset,
                    handle: 0,
                    data,
                    ownsHandle: false,
                    state: () => AssetState.Loaded,
                    progress: () => 1f
                );
                return true;
            }
            return false;
        }

        if (AssetSlot<T>.Loader != null)
            return AssetSlot<T>.Loader.TryGetLoaded(asset, out handle);

        if (AssetSlot<T>.AssetServer != null)
            return TryGetLoadedAssetServer(asset, AssetSlot<T>.AssetServer, out handle);

        if (AssetSlot<T>.CatalogTypeName is { } catalogTypeName)
        {
            if (!TryGetLoadedNativeHandle(asset.Id, catalogTypeName, out ulong rawHandle))
                return false;
            handle = new AssetHandle<T>(asset, rawHandle);
            return true;
        }

        return false;
    }

    internal static unsafe bool TryGetLoadedNativeHandle(AssetId id, string catalogTypeName, out ulong handle)
    {
        RuntimeReferenceGuards.RequireName(catalogTypeName, nameof(catalogTypeName));
        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(id.Value, new Span<byte>(idBytes, 16));
        byte[] typeBytes = RuntimeReferenceGuards.GetUtf8Bytes(catalogTypeName, nameof(catalogTypeName));
        ulong rawHandle = 0;
        fixed (byte* typePtr = typeBytes)
        {
            StatusCode status = NativeMethods.acacia_asset_get_loaded_ref(
                (IntPtr)idBytes,
                (IntPtr)typePtr,
                typeBytes.Length,
                (IntPtr)(&rawHandle)
            );
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"Asset loaded lookup failed for '{id}'", status)
                );
        }
        handle = rawHandle;
        return rawHandle != 0;
    }

    private static bool TryGetLoadedAssetServer<T>(
        AssetRef<T> asset,
        AssetServerAssetRegistration<T> registration,
        [NotNullWhen(true)] out AssetHandle<T>? handle
    )
        where T : Asset
    {
        if (!TryGetLoadedNativeHandle(asset.Id, registration.CatalogTypeName, out ulong rawHandle))
        {
            handle = null;
            return false;
        }
        var value = registration.Factory(asset.Id, rawHandle);
        handle = new AssetHandle<T>(asset, rawHandle, value);
        return true;
    }

    /// <summary>Return the catalog type name for an asset ID, or null when it cannot be resolved.</summary>
    public static string? GetCatalogType(AssetId id) =>
        ReadCatalogString(RequireAssetId(id, nameof(id)), NativeMethods.acacia_asset_type_name_ref);

    /// <summary>Return true when the catalog asset can be loaded as the requested asset wrapper type.</summary>
    public static bool IsCompatible<T>(AssetRef<T> asset)
        where T : Asset => IsCompatibleCore(asset, AssetSlot<T>.CatalogTypeName);

    /// <summary>Return the first catalog path or key for an asset ID, or null when it cannot be resolved.</summary>
    public static string? GetPath(AssetId id) =>
        ReadCatalogString(RequireAssetId(id, nameof(id)), NativeMethods.acacia_asset_path_ref);

    /// <summary>Return catalog dependencies declared by an asset.</summary>
    public static IReadOnlyList<AssetId> GetDependencies(AssetId id) =>
        ReadAssetIdList(
            RequireAssetId(id, nameof(id)),
            NativeMethods.acacia_asset_dependency_count_ref,
            NativeMethods.acacia_asset_dependency_ref
        );

    /// <summary>Return catalog assets that declare a dependency on this asset.</summary>
    public static IReadOnlyList<AssetId> GetDependents(AssetId id) =>
        ReadAssetIdList(
            RequireAssetId(id, nameof(id)),
            NativeMethods.acacia_asset_dependent_count_ref,
            NativeMethods.acacia_asset_dependent_ref
        );

    /// <summary>Reload an already tracked AssetServer asset from raw bytes.</summary>
    public static unsafe void Reload<T>(AssetRef<T> asset, ReadOnlySpan<byte> bytes)
        where T : Asset
    {
        RequireAssetRef(asset, nameof(asset));

        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(asset.Id.Value, new Span<byte>(idBytes, 16));

        StatusCode status;
        if (bytes.Length == 0)
        {
            status = NativeMethods.acacia_asset_reload_ref((IntPtr)idBytes, IntPtr.Zero, 0);
        }
        else
        {
            fixed (byte* dataPtr = bytes)
            {
                status = NativeMethods.acacia_asset_reload_ref((IntPtr)idBytes, (IntPtr)dataPtr, bytes.Length);
            }
        }

        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe($"Asset reload failed for '{asset}'", status));
    }

    /// <summary>
    /// Count the assets of type <typeparamref name="T"/> currently resident (tracked) in the
    /// asset server. This is a diagnostic for catching leaks of runtime-created assets — e.g.
    /// a runtime mesh whose <see cref="AssetRef{MeshAsset}"/> was dropped without a
    /// matching release — without hand-rolling a create/release balance counter.
    /// </summary>
    /// <remarks>
    /// The count includes EVERY resident asset of the type: authored assets loaded from the
    /// catalog AND anonymous assets minted at runtime by scripts. It is the live resident count,
    /// not a high-water mark — it falls when assets are released or evicted. Intended for
    /// diagnostics and tests, not as a hot-path metric.
    /// </remarks>
    /// <exception cref="InvalidOperationException">No catalog type name is registered for
    /// <typeparamref name="T"/>, or the native count query failed.</exception>
    public static unsafe int ResidentCount<T>()
        where T : Asset
    {
        string? typeName = AssetSlot<T>.CatalogTypeName;
        if (typeName is null)
            throw new InvalidOperationException(
                $"No catalog type name is registered for asset type '{typeof(T).Name}'."
            );

        byte[] typeBytes = RuntimeReferenceGuards.GetUtf8Bytes(typeName, nameof(typeName));
        fixed (byte* typePtr = typeBytes)
        {
            int count = NativeMethods.acacia_asset_resident_count((IntPtr)typePtr, typeBytes.Length);
            if (count < 0)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"Resident-count query failed for asset type '{typeName}'.")
                );
            return count;
        }
    }

    private static AssetHandle<T> MissingHandle<T>(AssetRef<T> asset, string error)
        where T : Asset =>
        new(
            asset,
            handle: 0,
            ownsHandle: false,
            state: () => AssetState.Missing,
            progress: () => 0f,
            error: () => error
        );

    private static unsafe AssetHandle<T> LoadAssetServer<T>(
        AssetRef<T> asset,
        AssetServerAssetRegistration<T> registration
    )
        where T : Asset
    {
        if (asset.IsEmpty)
            return MissingHandle(asset, "No asset is assigned.");

        int compatibility = GetCatalogCompatibility(asset.Id, registration.CatalogTypeName);
        if (compatibility < 0)
        {
            var error = NativeErrors.Describe($"Asset catalog compatibility lookup failed for '{asset}'");
            return new AssetHandle<T>(
                asset,
                handle: 0,
                ownsHandle: false,
                state: () => AssetState.Failed,
                progress: () => 0f,
                error: () => error
            );
        }
        if (compatibility == 0)
        {
            var actualType = GetCatalogType(asset.Id) ?? "unknown";
            var error = $"Asset '{asset}' is catalog type '{actualType}', not {registration.CatalogTypeName}.";
            return new AssetHandle<T>(
                asset,
                handle: 0,
                ownsHandle: false,
                state: () => AssetState.Failed,
                progress: () => 0f,
                error: () => error
            );
        }

        byte* id = stackalloc byte[16];
        UuidConvert.ToBigEndian(asset.Id.Value, new Span<byte>(id, 16));
        ulong handle;
        StatusCode status = NativeMethods.acacia_asset_load_ref((IntPtr)id, (IntPtr)(&handle));
        if (status != StatusCode.Ok)
        {
            var error = NativeErrors.Describe($"Asset load failed for '{asset}'", status);
            return new AssetHandle<T>(
                asset,
                handle: 0,
                ownsHandle: false,
                state: () => AssetState.Failed,
                progress: () => 0f,
                error: () => error
            );
        }
        if (handle == 0)
        {
            return new AssetHandle<T>(
                asset,
                handle: 0,
                ownsHandle: false,
                state: () => AssetState.Failed,
                progress: () => 0f,
                error: () => $"Asset load failed for '{asset}': native loader returned an empty handle."
            );
        }

        var value = registration.Factory(asset.Id, handle);
        return new AssetHandle<T>(asset, handle, value);
    }

    private delegate int AssetCatalogStringReader(IntPtr assetIdPtr, IntPtr outPtr, int outLen);

    private static unsafe string? ReadCatalogString(AssetId id, AssetCatalogStringReader reader)
    {
        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(id.Value, new Span<byte>(idBytes, 16));
        IntPtr idAddress = (IntPtr)idBytes;

        return NativeText.ReadOptional(
            (buffer, length) => reader(idAddress, buffer, length),
            $"Asset catalog string lookup failed for '{id}'"
        );
    }

    private delegate int AssetIdCountReader(IntPtr assetIdPtr);

    private delegate StatusCode AssetIdItemReader(IntPtr assetIdPtr, int index, IntPtr outAssetIdPtr);

    private static unsafe IReadOnlyList<AssetId> ReadAssetIdList(
        AssetId id,
        AssetIdCountReader countReader,
        AssetIdItemReader itemReader
    )
    {
        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(id.Value, new Span<byte>(idBytes, 16));

        int count = countReader((IntPtr)idBytes);
        if (count < 0)
            throw new InvalidOperationException(
                NativeErrors.Describe($"Asset catalog ID count lookup failed for '{id}'.")
            );
        if (count == 0)
            return Array.Empty<AssetId>();

        AssetId[] ids = new AssetId[count];
        byte* outBytes = stackalloc byte[16];
        for (int i = 0; i < ids.Length; i++)
        {
            var status = itemReader((IntPtr)idBytes, i, (IntPtr)outBytes);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"Asset catalog ID lookup failed for '{id}'", status)
                );
            ids[i] = RequireAssetId(
                AssetId.FromUuid(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(outBytes, 16))),
                $"asset[{i}]"
            );
        }

        return ids;
    }

    private static unsafe int GetCatalogCompatibility(AssetId id, string typeName)
    {
        RuntimeReferenceGuards.RequireName(typeName, nameof(typeName));

        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(id.Value, new Span<byte>(idBytes, 16));

        byte[] typeBytes = RuntimeReferenceGuards.GetUtf8Bytes(typeName, nameof(typeName));
        fixed (byte* typePtr = typeBytes)
        {
            return NativeMethods.acacia_asset_type_compatible_ref((IntPtr)idBytes, (IntPtr)typePtr, typeBytes.Length);
        }
    }

    private static bool IsCompatibleCore<T>(AssetRef<T> asset, string? catalogTypeName)
        where T : Asset
    {
        if (asset.IsEmpty || catalogTypeName is null)
            return false;

        int compatibility = GetCatalogCompatibility(asset.Id, catalogTypeName);
        if (compatibility < 0)
            throw new InvalidOperationException(
                NativeErrors.Describe($"Asset catalog compatibility lookup failed for '{asset}'.")
            );
        return compatibility == 1;
    }

    private static unsafe AssetHandle<T> LoadData<T>(AssetRef<T> asset)
        where T : Asset
    {
        if (asset.IsEmpty)
        {
            return new AssetHandle<T>(
                asset,
                handle: 0,
                ownsHandle: false,
                state: () => AssetState.Missing,
                progress: () => 0f,
                error: () => "No data asset is assigned."
            );
        }

        if (DataBridge.GetCached(asset.Id) is T value)
        {
            return new AssetHandle<T>(
                asset,
                handle: 0,
                value,
                ownsHandle: false,
                state: () => AssetState.Loaded,
                progress: () => 1f
            );
        }

        byte* id = stackalloc byte[16];
        UuidConvert.ToBigEndian(asset.Id.Value, new Span<byte>(id, 16));
        StatusCode status = NativeMethods.acacia_data_load_ref((IntPtr)id);
        if (status == StatusCode.Ok && DataBridge.GetCached(asset.Id) is T loaded)
        {
            return new AssetHandle<T>(
                asset,
                handle: 0,
                loaded,
                ownsHandle: false,
                state: () => AssetState.Loaded,
                progress: () => 1f
            );
        }

        // A failed managed load reports its error, with the field path, as the native last error.
        var error =
            status == StatusCode.Ok
                ? $"Data asset '{asset}' did not produce a compatible managed instance."
                : NativeErrors.Describe($"Data asset load failed for '{asset}'", status);

        return new AssetHandle<T>(
            asset,
            handle: 0,
            ownsHandle: false,
            state: () => AssetState.Failed,
            progress: () => 0f,
            error: () => error
        );
    }

    /// <summary>
    /// Load all assets matching a label. Returns an AssetGroupHandle for
    /// tracking progress.
    /// </summary>
    public static unsafe AssetGroupHandle LoadLabel(string label)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(label, nameof(label));
        ulong handle;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_asset_load_label((IntPtr)ptr, bytes.Length, (IntPtr)(&handle));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"Asset load label failed for '{label}'", status)
                );
        }
        return new AssetGroupHandle(handle);
    }

    /// <summary>
    /// Preload all assets matching a label at critical priority.
    /// Preloaded assets are pinned and will not be evicted.
    /// </summary>
    public static unsafe AssetGroupHandle PreloadLabel(string label)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(label, nameof(label));
        ulong handle;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_asset_preload((IntPtr)ptr, bytes.Length, (IntPtr)(&handle));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"Asset preload failed for '{label}'", status)
                );
        }
        return new AssetGroupHandle(handle);
    }

    /// <summary>
    /// Load all assets in a content group by group ID.
    /// </summary>
    public static unsafe AssetGroupHandle LoadGroup(uint groupId)
    {
        ulong handle;
        StatusCode status = NativeMethods.acacia_asset_load_group(groupId, (IntPtr)(&handle));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe($"Asset load group failed for group {groupId}", status)
            );
        return new AssetGroupHandle(handle);
    }

    /// <summary>
    /// Add a DLC catalog from binary data to the asset server.
    /// </summary>
    public static unsafe void AddCatalog(byte[] data)
    {
        ArgumentNullException.ThrowIfNull(data);
        if (data.Length == 0)
            throw new ArgumentException("Catalog data must not be empty.", nameof(data));

        fixed (byte* ptr = data)
        {
            StatusCode status = NativeMethods.acacia_asset_add_catalog((IntPtr)ptr, data.Length);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Add catalog failed", status));
        }
    }

    /// <summary>
    /// Unload all cached assets matching a label. Assets become eviction
    /// candidates. Handles held by scripts remain valid.
    /// Returns the number of assets unloaded.
    /// </summary>
    public static unsafe int UnloadLabel(string label)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(label, nameof(label));
        fixed (byte* ptr = bytes)
        {
            int count = NativeMethods.acacia_asset_unload_label((IntPtr)ptr, bytes.Length);
            if (count < 0)
                throw new InvalidOperationException(NativeErrors.Describe($"Unload label failed for '{label}'"));
            return count;
        }
    }

    private static AssetId RequireAssetId(AssetId id, string name)
    {
        RuntimeReferenceGuards.RequireAssetId(id, name);
        return id;
    }

    private static AssetRef<T> RequireAssetRef<T>(AssetRef<T> asset, string name)
        where T : Asset
    {
        RuntimeReferenceGuards.RequireAssetId(asset.Id, name);
        return asset;
    }

    /// <summary>
    /// Resolve an exact runtime catalog key, such as
    /// <c>project://assets/hero.png#sprite/idle.acaciadata</c>, to a typed reference.
    /// This queries the catalog without loading the asset. The asset must be
    /// included in the build's catalog; the key is not a filesystem lookup.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// The key is missing, its catalog type does not match T, T is unregistered,
    /// or the runtime catalog is unavailable.
    /// </exception>
    public static unsafe AssetRef<T> Resolve<T>(string key)
        where T : Asset
    {
        byte[] keyBytes = RuntimeReferenceGuards.GetUtf8Bytes(key, nameof(key));
        string typeName = AssetSlot<T>.CatalogTypeName
            ?? throw new InvalidOperationException(
                $"No catalog type name is registered for asset type '{typeof(T).Name}'."
            );
        byte* idBytes = stackalloc byte[16];
        fixed (byte* keyPtr = keyBytes)
        {
            StatusCode status = NativeMethods.acacia_asset_resolve_key(
                (IntPtr)keyPtr,
                keyBytes.Length,
                (IntPtr)idBytes
            );
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"Asset key lookup failed for '{key}'", status)
                );
        }
        AssetId id = RequireAssetId(
            AssetId.FromUuid(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16))),
            nameof(key)
        );
        string actualType = GetCatalogType(id)
            ?? throw new InvalidOperationException($"Asset key '{key}' resolved to an unknown asset '{id}'.");
        bool compatible = AssetSlot<T>.AssetServer is not null
            ? GetCatalogCompatibility(id, typeName) == 1
            : string.Equals(typeName, actualType, StringComparison.Ordinal);
        if (!compatible)
            throw new InvalidOperationException(
                $"Asset key '{key}' is catalog type '{actualType}', not '{typeName}' ({typeof(T).Name})."
            );
        return AssetRef<T>.From(id);
    }
}

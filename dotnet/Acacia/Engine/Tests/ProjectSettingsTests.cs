using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Fact]
    public void Get_ReturnsDefaults_WhenNotLoaded()
    {
        DataBridge.ClearCache();
        var physics = ProjectSettings.Get<Physics3DSettings>();
        Assert.Equal(AssetId.FromStableName("settings://physics"), physics.Id);
        Assert.Equal(0.016666f, physics.fixed_timestep, 5);
        Assert.Equal(4, physics.velocity_iterations);
    }

    [Fact]
    public void Get_ThrowsForNonSettingsType()
    {
        Assert.Throws<InvalidOperationException>(() =>
            ProjectSettings.Get<TestDataAsset>());
    }

    [Fact]
    public void Get_ReturnsCachedInstance()
    {
        DataBridge.ClearCache();

        // First call returns a new default
        var first = ProjectSettings.Get<InputSettings>();
        Assert.Equal("KeyboardMouse", first.default_scheme);

        LoadDataAsset("settings://input", "type = \"InputSettings\"\ndefault_scheme = \"Gamepad\"");
        var result = ProjectSettings.Get<InputSettings>();
        Assert.Equal(AssetId.FromStableName("settings://input"), result.Id);
        Assert.Equal("Gamepad", result.default_scheme);
    }

    [Fact]
    public void Physics3DSettings_DefaultValues()
    {
        var s = new Physics3DSettings();
        Assert.Equal(new System.Numerics.Vector3(0f, -9.81f, 0f), s.gravity);
        Assert.Equal(0.016666f, s.fixed_timestep, 5);
        Assert.Equal(4, s.velocity_iterations);
        Assert.Equal(1, s.stabilization_iterations);
        Assert.True(s.ccd_enabled);
        Assert.Equal(0.1f, s.sleep_linear_threshold);
        Assert.Equal(0.1f, s.sleep_angular_threshold);
        Assert.Equal(2.0f, s.sleep_time_threshold);
        Assert.Equal(0.5f, s.default_friction);
        Assert.Equal(0.0f, s.default_restitution);
        Assert.Equal(CombineMode.Average, s.friction_combine);
        Assert.Equal(CombineMode.Average, s.restitution_combine);
    }

    [Fact]
    public void Physics2DSettings_DefaultValues()
    {
        var s = new Physics2DSettings();
        Assert.Equal(new System.Numerics.Vector2(0f, -9.81f), s.gravity);
        Assert.Equal(0.1f, s.sleep_linear_threshold);
        Assert.Equal(CombineMode.Average, s.friction_combine);
        Assert.Equal(CombineMode.Average, s.restitution_combine);
    }

    [Fact]
    public void PhysicsSettings_LoadTypedCombineModes()
    {
        DataBridge.ClearCache();

        LoadDataAsset(
            "settings://physics",
            "type = \"Physics3DSettings\"\nfriction_combine = 2\nrestitution_combine = 3");
        LoadDataAsset(
            "settings://physics2d",
            "type = \"Physics2DSettings\"\nfriction_combine = 1\nrestitution_combine = 2");

        var physics3d = ProjectSettings.Get<Physics3DSettings>();
        var physics2d = ProjectSettings.Get<Physics2DSettings>();

        Assert.Equal(CombineMode.Maximum, physics3d.friction_combine);
        Assert.Equal(CombineMode.Multiply, physics3d.restitution_combine);
        Assert.Equal(CombineMode.Minimum, physics2d.friction_combine);
        Assert.Equal(CombineMode.Maximum, physics2d.restitution_combine);
    }

    [Fact]
    public void LayerSettings_DefaultValues()
    {
        var s = new LayerSettings();
        Assert.StartsWith("Default,", s.layer_names);
        Assert.Equal(32, s.collision_matrix_3d.Length);
        Assert.Equal(32, s.collision_matrix_2d.Length);
        Assert.Equal(0xFFFFFFFFL, s.collision_matrix_3d[0]);
        Assert.Equal(0xFFFFFFFFL, s.collision_matrix_2d[31]);
    }

    [Fact]
    public void AudioMixerSettings_DefaultValues()
    {
        var s = new AudioMixerSettings();
        Assert.Equal(48000, s.sample_rate);
        Assert.Equal(512, s.buffer_size);
        Assert.Equal(64, s.physical_voices);
        Assert.Equal(512, s.virtual_voices);
        Assert.Equal(343.0f, s.speed_of_sound);
    }

    [Fact]
    public void TerrainSettings_DefaultValues()
    {
        var s = new TerrainSettings();
        Assert.Equal(4, s.grid_size_x);
        Assert.Equal(256.0f, s.tile_world_size);
        Assert.Equal(513, s.heightmap_resolution);
        Assert.Equal("R16Unorm", s.heightmap_format);
    }

    [Fact]
    public void TomlReader_ToLongArray()
    {
        var list = new System.Collections.Generic.List<object> { 1L, 2L, 3L };
        var result = TomlReader.ToLongArray(list);
        Assert.Equal(new long[] { 1, 2, 3 }, result);
    }

    [Fact]
    public void TomlReader_ToIntArray()
    {
        var list = new System.Collections.Generic.List<object> { 10L, 20L, 30L };
        var result = TomlReader.ToIntArray(list);
        Assert.Equal(new int[] { 10, 20, 30 }, result);
    }

    [Fact]
    public void TomlReader_ToFloatArray()
    {
        var list = new System.Collections.Generic.List<object> { 1.5, 2.5, 3.5 };
        var result = TomlReader.ToFloatArray(list);
        Assert.Equal(3, result.Length);
        Assert.Equal(1.5f, result[0], 5);
        Assert.Equal(2.5f, result[1], 5);
        Assert.Equal(3.5f, result[2], 5);
    }

    [Fact]
    public void InputSettings_DefaultValues()
    {
        var s = new InputSettings();
        Assert.Equal("KeyboardMouse", s.default_scheme);
        Assert.Equal(120, s.log_capacity);
    }

    [Fact]
    public void AcaciaRenderPipelineAsset_DefaultValues()
    {
        var s = new AcaciaRenderPipelineAsset();

        Assert.Equal("", s.default_camera3d_renderer);
        Assert.Equal("", s.default_camera2d_renderer);
        Assert.True(s.DefaultCamera3DRenderer.IsEmpty);
        Assert.True(s.DefaultCamera2DRenderer.IsEmpty);

        var renderer3DId = AssetId.New();
        s.DefaultCamera3DRenderer = AssetRef<AcaciaRenderer3DAsset>.From(renderer3DId);
        Assert.Equal(renderer3DId.ToString(), s.default_camera3d_renderer);
        Assert.Equal(renderer3DId, s.DefaultCamera3DRenderer.Id);
        Assert.Equal(renderer3DId, s.DefaultRendererFor(AcaciaRenderSourceKind.Camera3D).Id);

        var renderer2DId = AssetId.New();
        s.DefaultCamera2DRenderer = AssetRef<AcaciaRenderer2DAsset>.From(renderer2DId);
        Assert.Equal(renderer2DId.ToString(), s.default_camera2d_renderer);
        Assert.Equal(renderer2DId, s.DefaultCamera2DRenderer.Id);
        Assert.Equal(renderer2DId, s.DefaultRendererFor(AcaciaRenderSourceKind.Camera2D).Id);

        s.DefaultCamera3DRenderer = AssetRef<AcaciaRenderer3DAsset>.Empty;
        s.DefaultCamera2DRenderer = AssetRef<AcaciaRenderer2DAsset>.Empty;
        Assert.Equal("", s.default_camera3d_renderer);
        Assert.Equal("", s.default_camera2d_renderer);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_DefaultValues()
    {
        var s = new AcaciaRenderer3DAsset();

        Assert.Equal(AcaciaRenderer3DPath.Forward, s.rendering_path);
        Assert.Equal(AcaciaRenderer3DPath.Forward, s.RenderingPath);
        Assert.Equal(1.0f, s.render_scale, 5);
        Assert.Equal(1.0f, s.RenderScale, 5);
        Assert.Equal(AcaciaHdrRenderTargetFormat.Rgba16Float, s.hdr_format);
        Assert.Equal(AcaciaHdrRenderTargetFormat.Rgba16Float, s.HdrFormat);
        Assert.Equal(AcaciaLdrRenderTargetFormat.Rgba8UnormSrgb, s.ldr_format);
        Assert.Equal(AcaciaLdrRenderTargetFormat.Rgba8UnormSrgb, s.LdrFormat);
        Assert.Equal(AcaciaDepthRenderTargetFormat.Depth32Float, s.depth_format);
        Assert.Equal(AcaciaDepthRenderTargetFormat.Depth32Float, s.DepthFormat);
        Assert.Equal(1, s.sample_count);
        Assert.Equal(1, s.SampleCount);
        Assert.Equal(AcaciaMsaaSampleCount.One, s.MsaaSampleCount);
        Assert.Empty(s.feature_assets);
        Assert.Empty(s.FeatureAssets);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_TypedApiWrapsSerializedFields()
    {
        var gbufferId = AssetId.New();
        var tonemapId = AssetId.New();
        var s = new AcaciaRenderer3DAsset
        {
            RenderingPath = AcaciaRenderer3DPath.Deferred,
            RenderScale = 0.5f,
            HdrFormat = AcaciaHdrRenderTargetFormat.Rgba32Float,
            LdrFormat = AcaciaLdrRenderTargetFormat.Bgra8UnormSrgb,
            DepthFormat = AcaciaDepthRenderTargetFormat.Depth24PlusStencil8,
            MsaaSampleCount = AcaciaMsaaSampleCount.One,
        };

        s.SetFeatureAssets(
            AssetRef<AcaciaRendererFeatureAsset>.From(gbufferId),
            AssetRef<AcaciaRendererFeatureAsset>.From(tonemapId));

        Assert.Equal(AcaciaRenderer3DPath.Deferred, s.rendering_path);
        Assert.Equal(0.5f, s.render_scale, 5);
        Assert.Equal(AcaciaHdrRenderTargetFormat.Rgba32Float, s.hdr_format);
        Assert.Equal(AcaciaLdrRenderTargetFormat.Bgra8UnormSrgb, s.ldr_format);
        Assert.Equal(AcaciaDepthRenderTargetFormat.Depth24PlusStencil8, s.depth_format);
        Assert.Equal(1, s.sample_count);
        Assert.Equal(new[] { gbufferId.ToString(), tonemapId.ToString() }, s.feature_assets);
        Assert.Equal(new[] { gbufferId, tonemapId }, s.FeatureAssets.Select(asset => asset.Id).ToArray());

        s.ClearFeatureAssets();
        Assert.Empty(s.feature_assets);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ToPipelineConfigTomlSerializesRenderTargetSettings()
    {
        var s = new AcaciaRenderer3DAsset
        {
            render_scale = 0.75f,
            hdr_format = AcaciaHdrRenderTargetFormat.Rg11B10Ufloat,
            ldr_format = AcaciaLdrRenderTargetFormat.Bgra8Unorm,
            depth_format = AcaciaDepthRenderTargetFormat.Depth24Plus,
        };

        Assert.Equal(
            "type = \"AcaciaRenderer3DAsset\"\nrendering_path = 0\n\n[render_target]\nrender_scale = 0.75\nhdr_format = \"rg11b10_ufloat\"\nldr_format = \"bgra8_unorm\"\ndepth_format = \"depth24_plus\"\nsample_count = 1\n",
            s.ToPipelineConfigToml());
    }

    [Theory]
    [InlineData(AcaciaRenderer3DPath.Forward, 0)]
    [InlineData(AcaciaRenderer3DPath.ForwardPlus, 1)]
    [InlineData(AcaciaRenderer3DPath.Deferred, 2)]
    public void AcaciaRenderer3DAsset_ToPipelineConfigTomlEmitsRenderingPath(
        AcaciaRenderer3DPath path, int expected)
    {
        var s = new AcaciaRenderer3DAsset { RenderingPath = path };

        Assert.Contains(
            $"rendering_path = {expected}\n",
            s.ToPipelineConfigToml());
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ToPipelineConfigTomlPreservesOrderAndEnabledState()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeature\"\norder = 1");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeature\"\nenabled = false\norder = 2");
        var s = new AcaciaRenderer3DAsset
        {
            feature_assets = new[] { compositeId.ToString(), opaqueId.ToString() },
        };

        Assert.Equal(
            "type = \"AcaciaRenderer3DAsset\"\nrendering_path = 0\n\n[render_target]\nrender_scale = 1\nhdr_format = \"rgba16_float\"\nldr_format = \"rgba8_unorm_srgb\"\ndepth_format = \"depth32_float\"\nsample_count = 1\n\n[[features]]\nid = \"acacia::opaque_unlit\"\nenabled = true\n\n[[features]]\nid = \"acacia::composite\"\nenabled = false\n",
            s.ToPipelineConfigToml());
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ToPipelineConfigTomlUsesFeatureAssetsAndSettings()
    {
        DataBridge.ClearCache();
        var shadowId = AssetId.New();
        var tonemapId = AssetId.New();
        LoadDataAsset(
            shadowId.ToString(),
            "type = \"AcaciaShadowFeature\"\norder = 1\natlas_size = 2048\ncascade_count = 2");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeature\"\nenabled = false\norder = 2\nexposure = 1.25\ncontrast = 0.9");
        var s = new AcaciaRenderer3DAsset
        {
            feature_assets = new[] { tonemapId.ToString(), shadowId.ToString() },
        };

        Assert.Equal(
            "type = \"AcaciaRenderer3DAsset\"\nrendering_path = 0\n\n[render_target]\nrender_scale = 1\nhdr_format = \"rgba16_float\"\nldr_format = \"rgba8_unorm_srgb\"\ndepth_format = \"depth32_float\"\nsample_count = 1\n\n[[features]]\nid = \"acacia::shadow_csm\"\nenabled = true\nsettings = { atlas_size = 2048, cascade_count = 2, max_distance = 100, depth_bias = 0.005, slope_bias = 1.5, normal_bias = 0.02, filter_radius = 1, cascade_split_lambda = 0.5, quality = 1 }\n\n[[features]]\nid = \"acacia::tonemap\"\nenabled = false\nsettings = { exposure = 1.25, contrast = 0.9 }\n",
            s.ToPipelineConfigToml());
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ToPipelineConfigTomlSerializesShadowAndTonemapSettings()
    {
        DataBridge.ClearCache();
        var shadowId = AssetId.New();
        var tonemapId = AssetId.New();
        LoadDataAsset(
            shadowId.ToString(),
            "type = \"AcaciaShadowFeature\"\natlas_size = 4096\ncascade_count = 3\nmax_distance = 250.0\ndepth_bias = 0.01\nslope_bias = 0.02\nnormal_bias = 0.03\nfilter_radius = 2\ncascade_split_lambda = 0.75\nquality = 2");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeature\"\nexposure = 1.5\ncontrast = 1.2\norder = 1");
        var s = new AcaciaRenderer3DAsset
        {
            feature_assets = new[] { shadowId.ToString(), tonemapId.ToString() },
        };

        Assert.Equal(
            "type = \"AcaciaRenderer3DAsset\"\nrendering_path = 0\n\n[render_target]\nrender_scale = 1\nhdr_format = \"rgba16_float\"\nldr_format = \"rgba8_unorm_srgb\"\ndepth_format = \"depth32_float\"\nsample_count = 1\n\n[[features]]\nid = \"acacia::shadow_csm\"\nenabled = true\nsettings = { atlas_size = 4096, cascade_count = 3, max_distance = 250, depth_bias = 0.01, slope_bias = 0.02, normal_bias = 0.03, filter_radius = 2, cascade_split_lambda = 0.75, quality = 2 }\n\n[[features]]\nid = \"acacia::tonemap\"\nenabled = true\nsettings = { exposure = 1.5, contrast = 1.2 }\n",
            s.ToPipelineConfigToml());
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ToPipelineConfigTomlSerializesNativePostFeature()
    {
        DataBridge.ClearCache();
        var bloomId = AssetId.New();
        LoadDataAsset(
            bloomId.ToString(),
            "type = \"AcaciaBloomFeature\"\nthreshold = 1.25\nintensity = 0.9\nscatter = 0.35\nmax_iterations = 5");
        var s = new AcaciaRenderer3DAsset
        {
            feature_assets = new[] { bloomId.ToString() },
        };

        var toml = s.ToPipelineConfigToml();

        Assert.Contains("id = \"acacia::bloom\"", toml, StringComparison.Ordinal);
        Assert.Contains("settings = { threshold = 1.25, intensity = 0.9, scatter = 0.35, max_iterations = 5 }", toml, StringComparison.Ordinal);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ToPipelineConfigTomlSerializesSkyboxCubemapSettings()
    {
        DataBridge.ClearCache();
        var skyboxId = AssetId.New();
        LoadDataAsset(
            skyboxId.ToString(),
            "type = \"AcaciaSkyboxFeature\"\nintensity = 1.5\nface_px = \"project://assets/sky/px.png\"\nface_nx = \"project://assets/sky/nx.png\"\nface_py = \"project://assets/sky/py.png\"\nface_ny = \"project://assets/sky/ny.png\"\nface_pz = \"project://assets/sky/pz.png\"\nface_nz = \"project://assets/sky/nz.png\"");
        var s = new AcaciaRenderer3DAsset
        {
            feature_assets = new[] { skyboxId.ToString() },
        };

        var toml = s.ToPipelineConfigToml();

        Assert.Contains("id = \"acacia::skybox\"", toml, StringComparison.Ordinal);
        Assert.Contains(
            "settings = { intensity = 1.5, face_px = \"project://assets/sky/px.png\", face_nx = \"project://assets/sky/nx.png\", face_py = \"project://assets/sky/py.png\", face_ny = \"project://assets/sky/ny.png\", face_pz = \"project://assets/sky/pz.png\", face_nz = \"project://assets/sky/nz.png\" }",
            toml,
            StringComparison.Ordinal);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ToPipelineConfigTomlOmitsUnsetSkyboxFaces()
    {
        DataBridge.ClearCache();
        var skyboxId = AssetId.New();
        LoadDataAsset(
            skyboxId.ToString(),
            "type = \"AcaciaSkyboxFeature\"");
        var s = new AcaciaRenderer3DAsset
        {
            feature_assets = new[] { skyboxId.ToString() },
        };

        var toml = s.ToPipelineConfigToml();

        Assert.Contains("id = \"acacia::skybox\"", toml, StringComparison.Ordinal);
        Assert.Contains("settings = { intensity = 1 }", toml, StringComparison.Ordinal);
        Assert.DoesNotContain("face_px", toml, StringComparison.Ordinal);
    }

    [Fact]
    public void AcaciaSkyboxFeature_ValidateRejectsPartialFacesAndBadIntensity()
    {
        DataBridge.ClearCache();
        var skyboxId = AssetId.New();
        LoadDataAsset(
            skyboxId.ToString(),
            "type = \"AcaciaSkyboxFeature\"\nintensity = -1.0\nface_px = \"project://assets/sky/px.png\"");
        var s = new AcaciaRenderer3DAsset
        {
            feature_assets = new[] { skyboxId.ToString() },
        };

        var diagnostics = s.Validate();

        Assert.Contains(diagnostics, d => d.Code == "ACRP120" && d.Message.Contains("intensity", StringComparison.Ordinal));
        Assert.Contains(diagnostics, d => d.Code == "ACRP120" && d.Message.Contains("face_nx", StringComparison.Ordinal));
        Assert.Contains(diagnostics, d => d.Code == "ACRP120" && d.Message.Contains("face_nz", StringComparison.Ordinal));
        Assert.DoesNotContain(diagnostics, d => d.Code == "ACRP120" && d.Message.Contains("'face_px'", StringComparison.Ordinal));
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ToPipelineConfigTomlSerializesIndirectDrawFeature()
    {
        DataBridge.ClearCache();
        var indirectId = AssetId.New();
        var opaqueId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            indirectId.ToString(),
            "type = \"AcaciaIndirectDrawFeature\"\nmax_draws = 512\ncompact_draws = true");
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeature\"\norder = 1");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeature\"\norder = 2");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeature\"\norder = 3");
        var s = new AcaciaRenderer3DAsset
        {
            feature_assets = new[]
            {
                indirectId.ToString(),
                opaqueId.ToString(),
                tonemapId.ToString(),
                compositeId.ToString(),
            },
        };

        var diagnostics = s.Validate();
        var toml = s.ToPipelineConfigToml();

        Assert.Empty(diagnostics);
        Assert.Contains("id = \"acacia::indirect_draw\"", toml, StringComparison.Ordinal);
        Assert.Contains("settings = { max_draws = 512, compact_draws = true }", toml, StringComparison.Ordinal);
    }

    [Fact]
    public void AcaciaRenderPipeline_LoadProjectCameraRenderer_ThrowsWhenUnset()
    {
        DataBridge.ClearCache();

        Assert.Throws<InvalidOperationException>(
            () => AcaciaRenderPipeline.LoadProjectCameraRenderer(AcaciaRenderSourceKind.Camera3D));
    }

    [Fact]
    public void AcaciaRenderPipeline_LoadProjectCameraRenderer_LoadsConfiguredRenderer()
    {
        DataBridge.ClearCache();
        var rendererId = AssetId.New();
        var gbufferId = AssetId.New();
        var tonemapId = AssetId.New();
        LoadDataAsset(
            gbufferId.ToString(),
            "type = \"AcaciaGBufferFeature\"");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeature\"\norder = 1");
        LoadDataAsset(
            rendererId.ToString(),
            $"type = \"AcaciaRenderer3DAsset\"\nfeature_assets = [\"{gbufferId}\", \"{tonemapId}\"]");
        LoadDataAsset(
            "settings://render_pipeline",
            $"type = \"AcaciaRenderPipelineAsset\"\ndefault_camera3d_renderer = \"{rendererId}\"");

        var renderer = AcaciaRenderPipeline.LoadProjectCameraRenderer(AcaciaRenderSourceKind.Camera3D);

        Assert.Equal(rendererId, renderer.Id);
        Assert.Equal(new[] { gbufferId.ToString(), tonemapId.ToString() }, renderer.feature_assets);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ValidateAcceptsForwardFeatureSet()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeature\"");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeature\"\norder = 1");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeature\"\norder = 2");
        var s = new AcaciaRenderer3DAsset
        {
            feature_assets = new[] { opaqueId.ToString(), tonemapId.ToString(), compositeId.ToString() },
        };

        Assert.Empty(s.Validate());
    }

    [Fact]
    public void AcaciaRenderer2DAsset_ValidateAccepts2DFeatureSet()
    {
        DataBridge.ClearCache();
        var render2dId = AssetId.New();
        var overlayId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            render2dId.ToString(),
            "type = \"AcaciaRender2DFeature\"");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeature\"\norder = 1");
        LoadDataAsset(
            overlayId.ToString(),
            "type = \"AcaciaUiOverlayFeature\"\norder = 2");
        var s = new AcaciaRenderer2DAsset
        {
            feature_assets = new[] { render2dId.ToString(), compositeId.ToString(), overlayId.ToString() },
        };

        Assert.Empty(s.Validate());
    }
}

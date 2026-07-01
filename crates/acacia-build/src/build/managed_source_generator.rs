use std::path::{Path, PathBuf};

use super::{workspace_root, CliError};

fn xml_attribute_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// Side-effect guard returned from [`inject_source_generator_targets`]. Wraps
/// the targets-file path so the caller can clean it up after `dotnet build`
/// runs, regardless of exit status.
pub(super) struct InjectedTargets {
    pub(super) path: Option<PathBuf>,
}

impl InjectedTargets {
    pub(super) fn cleanup(self) -> std::io::Result<()> {
        if let Some(path) = self.path {
            std::fs::remove_file(&path)?;
        }
        Ok(())
    }
}

/// Ensure the Roslyn analyzer DLL we reference from the AOT publish paths'
/// `Directory.Build.targets` is built and current. Both WASM AOT and Native
/// AOT use a prebuilt `<Analyzer Include="...dll" />` rather than a
/// `<ProjectReference>` because the ProjectReference graph trips
/// `PublishTrimmed=true` / `PublishAot=true` against the netstandard2.0
/// generator csproj (NETSDK1124 / NETSDK1207). That means the source generator
/// output ships only as fresh as the last manual build of the SourceGenerator
/// csproj. Run `dotnet build -c Release` once per build so edits to
/// `BehaviourRegistrationGenerator.cs` actually surface. The build is
/// incremental (~1s when up-to-date).
pub(super) fn ensure_source_generator_dll() -> Result<(), CliError> {
    let csproj =
        workspace_root().join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj");
    let output = std::process::Command::new("dotnet")
        .arg("build")
        .arg(&csproj)
        .arg("-c")
        .arg("Release")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .output()
        .map_err(|err| {
            CliError::Other(format!(
                "failed to invoke `dotnet build` for the Acacia source generator: {err}"
            ))
        })?;
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "Acacia source generator build failed (exit {:?}).\nstdout:\n{}\nstderr:\n{}",
            output.status.code(),
            stdout,
            stderr,
        )));
    }
    Ok(())
}

/// Write a temporary `Directory.Build.targets` next to the user's script
/// csproj that injects the Acacia source generator as an analyzer. This
/// matches what managed metadata test fixtures do explicitly
/// and unblocks user projects that only reference the engine.
///
/// If the user already supplied a `Directory.Build.targets`, leave it
/// alone -- their project knows what it's doing.
pub(super) fn inject_source_generator_targets(csproj: &Path) -> Result<InjectedTargets, CliError> {
    inject_source_generator_targets_with_extra_compile(csproj, None, None)
}

pub(super) fn inject_source_generator_targets_with_extra_compile(
    csproj: &Path,
    extra_compile: Option<&Path>,
    browser_engine_dll: Option<&Path>,
) -> Result<InjectedTargets, CliError> {
    let Some(scripts_dir) = csproj.parent() else {
        return Ok(InjectedTargets { path: None });
    };
    let targets_path = scripts_dir.join("Directory.Build.targets");
    if targets_path.exists() {
        if extra_compile.is_some() || browser_engine_dll.is_some() {
            return Err(CliError::Other(format!(
                "browser-wasm script build requires temporary Acacia MSBuild targets, but {} already exists",
                targets_path.display()
            )));
        }
        return Ok(InjectedTargets { path: None });
    }

    let extra_compile = extra_compile.map(msbuild_absolute_path).transpose()?;
    let browser_engine_dll = browser_engine_dll.map(msbuild_absolute_path).transpose()?;
    let generator_csproj =
        workspace_root().join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj");
    let generator_dll = workspace_root().join(
        "dotnet/Acacia/SourceGenerator/bin/Release/netstandard2.0/Acacia.SourceGenerator.dll",
    );
    let source_generator_global_properties_to_remove = "BaseOutputPath;BaseIntermediateOutputPath;AcaciaGameAssembly;AcaciaEntryAssembly;AcaciaEnginePackageDefines;AcaciaMetadataAssemblyList;DirectoryBuildPropsPath;DirectoryBuildTargetsPath";
    // The browser exports source references `GeneratedRuntimeBootstrap`, which the
    // Acacia source generator emits ONLY into the entry assembly. `dotnet publish
    // <entry>` transitively builds referenced library csprojs with `AcaciaBrowser`
    // still set (it is a global property), so gating this compile item on that
    // alone would (wrongly) pull `AcaciaBrowserExports.g.cs` into every library and
    // fail its compile with CS0103. Gate on the entry assembly too so only the
    // bootstrap-owning assembly compiles it.
    let extra_compile_item = extra_compile
        .as_ref()
        .map(|path| {
            format!(
                r#"
  <ItemGroup Condition="'$(AcaciaBrowser)' == 'true' And '$(AcaciaEntryAssembly)' == 'true'">
    <Compile Include="{}" Link="AcaciaBrowserExports.g.cs" />
  </ItemGroup>"#,
                xml_attribute_escape(&path.display().to_string())
            )
        })
        .unwrap_or_default();
    let browser_engine_reference_item = browser_engine_dll
        .as_ref()
        .map(|path| {
            format!(
                r#"
  <ItemGroup Condition="'$(AcaciaBrowser)' == 'true'">
    <Reference Remove="Acacia.Engine" />
    <Reference Include="Acacia.Engine">
      <HintPath>{}</HintPath>
    </Reference>
  </ItemGroup>"#,
                xml_attribute_escape(&path.display().to_string())
            )
        })
        .unwrap_or_default();

    // For the Native AOT publish we use a pre-built analyzer DLL (`<Analyzer>`)
    // rather than `<ProjectReference>`: PublishAot walks the project-reference
    // graph and chokes on the analyzer csproj's netstandard2.0 target framework
    // (NETSDK1124 / NETSDK1207). CoreCLR builds use the ProjectReference path so
    // the analyzer source-of-truth stays one csproj that MSBuild builds on
    // demand.
    let body = format!(
        r#"<Project>
  <!-- Auto-generated by acacia build. Removed at the end of the build. -->
  <PropertyGroup>
    <!-- Marks this assembly as the game's leaf assembly. The Acacia source
         generator emits GeneratedRuntimeBootstrap (FFI surface) only in
         assemblies that set this. Acacia.Engine.csproj does not set it,
         so the engine library stops emitting duplicate FFI symbols. -->
    <AcaciaGameAssembly>true</AcaciaGameAssembly>
  </PropertyGroup>
  <ItemGroup>
    <CompilerVisibleProperty Include="AcaciaGameAssembly" />
    <CompilerVisibleProperty Include="AcaciaBrowser" />
    <CompilerVisibleProperty Include="AcaciaWebBridgeC" />
  </ItemGroup>
  <PropertyGroup Condition="'$(AcaciaBrowser)' == 'true'">
    <DefineConstants>$(DefineConstants);ACACIA_BROWSER</DefineConstants>
  </PropertyGroup>
  <!-- The browser publish runs `dotnet publish <entry>` with app/exe-only
       properties (OutputType=Exe, StartupObject=...GeneratedRuntimeBootstrap)
       passed as global properties. Global properties propagate into every
       ProjectReference build, which would make each referenced library a startup
       exe and fail its compile (CS1555: no Main / no entry-only bootstrap type).
       Undefine them for referenced projects so libraries build as libraries; the
       entry keeps them. AcaciaBrowser itself stays defined so libraries still
       compile with the ACACIA_BROWSER surface. -->
  <ItemDefinitionGroup Condition="'$(AcaciaBrowser)' == 'true'">
    <ProjectReference>
      <UndefineProperties>%(UndefineProperties);OutputType;StartupObject</UndefineProperties>
    </ProjectReference>
  </ItemDefinitionGroup>
  <PropertyGroup Condition="'$(AcaciaEnginePackageDefines)' != ''">
    <DefineConstants>$(DefineConstants);$(AcaciaEnginePackageDefines)</DefineConstants>
  </PropertyGroup>
  <!-- Size-focused knobs for the self-contained CoreCLR desktop publish
       (`acacia build` under the release or dist profile).
       publish_coreclr_self_contained
       sets AcaciaSelfContainedPublish=true as a global property to activate this
       block; the dev framework-dependent build, NativeAOT, and browser paths never
       set it, so these defaults never touch fast-iteration or device builds.
       Because the self-contained CoreCLR publish is only ever invoked for the
       Release/Dist profiles, gating on this marker also scopes the release-only
       feature switches to Release/Dist automatically.

       Every property applies only when the game has not already set it
       (Condition="'$(Prop)' == ''"), so a project that needs the framework default
       back sets the property in its own script csproj (Directory.Build.targets is
       imported last, so the csproj value wins the condition). -->
  <PropertyGroup Condition="'$(AcaciaSelfContainedPublish)' == 'true'">
    <!-- Drop the app-local ICU globalization payload (libicu*/icudt*.dat) and run
         in invariant-culture mode. This is the largest single size lever on a
         non-trimmed self-contained publish. A game that formats or parses
         culture-sensitive numbers, dates, or strings restores full ICU by setting
         <InvariantGlobalization>false</InvariantGlobalization> in its script
         csproj. -->
    <InvariantGlobalization Condition="'$(InvariantGlobalization)' == ''">true</InvariantGlobalization>
    <!-- Release/Dist ship without a managed debugger attach surface or verbose
         framework diagnostics. These are runtime-config feature switches: on a
         non-trimmed CoreCLR publish they harden the shipped runtimeconfig.json
         rather than removing IL, so their byte win is small, but they are the
         standard shipping posture and each stays overridable per-game. The dev
         profile uses the framework-dependent build path and never reaches this
         block, so debugging and diagnostics stay fully on for iteration. -->
    <DebuggerSupport Condition="'$(DebuggerSupport)' == ''">false</DebuggerSupport>
    <UseSystemResourceKeys Condition="'$(UseSystemResourceKeys)' == ''">true</UseSystemResourceKeys>
    <EventSourceSupport Condition="'$(EventSourceSupport)' == ''">false</EventSourceSupport>
    <EnableUnsafeBinaryFormatterSerialization Condition="'$(EnableUnsafeBinaryFormatterSerialization)' == ''">false</EnableUnsafeBinaryFormatterSerialization>
    <MetadataUpdaterSupport Condition="'$(MetadataUpdaterSupport)' == ''">false</MetadataUpdaterSupport>
    <HttpActivityPropagationSupport Condition="'$(HttpActivityPropagationSupport)' == ''">false</HttpActivityPropagationSupport>
    <!-- ReadyToRun stays ON by default (precompiled native code cuts JIT startup
         cost). A game that prefers a smaller payload at the cost of slower cold
         start opts out with
         <AcaciaPublishReadyToRun>false</AcaciaPublishReadyToRun>. This mapping,
         not a -p:PublishReadyToRun global, is why the opt-out can win: a global
         property would override any csproj value. -->
    <AcaciaPublishReadyToRun Condition="'$(AcaciaPublishReadyToRun)' == ''">true</AcaciaPublishReadyToRun>
    <PublishReadyToRun>$(AcaciaPublishReadyToRun)</PublishReadyToRun>
  </PropertyGroup>
  <PropertyGroup Condition="'$(AcaciaNativeAot)' == 'true'">
    <!-- Native AOT publish: produce a shared library so the Rust host's
         dlsym(library, "acacia_managed_init") can find the entry point.
         Default OutputType for the user game csproj is Library; combined
         with NativeLib=Shared the AOT compiler emits libGameAssembly.dylib
         with [UnmanagedCallersOnly] methods as exported symbols. -->
    <NativeLib>Shared</NativeLib>
  </PropertyGroup>
  <PropertyGroup Condition="'$(AcaciaNativeAot)' == 'true' And '$(RuntimeIdentifier)' != '' And $(RuntimeIdentifier.StartsWith('ios'))">
    <!-- iOS statically links the managed runtime into the app binary (no
         dlopen on device), so override the shared library with a static
         archive (`GameAssembly.a`) that Xcode links. PublishAotUsingRuntimePack
         is mandatory here: without it the SDK refuses AOT for ios* RIDs with
         NETSDK1203. -->
    <NativeLib>Static</NativeLib>
    <PublishAotUsingRuntimePack>true</PublishAotUsingRuntimePack>
  </PropertyGroup>
  <ItemGroup Condition="'$(AcaciaNativeAot)' == 'true'">
    <!-- Root the game (leaf) assembly so ILC keeps its [UnmanagedCallersOnly]
         GeneratedRuntimeBootstrap FFI forwarders (including the engine
         forwarders the source generator emits here); nothing statically
         references them because the Rust host binds them via dlsym at runtime. -->
    <TrimmerRootAssembly Include="$(AssemblyName)" />
    <!-- Whole-assembly root of Acacia.Engine. ILC already auto-roots the
         engine's [UnmanagedCallersOnly] exports reached through the rooted game
         assembly's forwarders, but engine code paths reached ONLY via FFI
         dispatch or reflection (e.g. the MakeGenericMethod sites in
         SerializeField / component-collection handling) are invisible to the
         static reachability graph and would be trimmed. Rooting the whole
         engine assembly keeps every such path, at the cost of ~2.14 MB of IL
         that most games never touch.

         AcaciaRootEngineAssembly gates this root. It defaults to rooted (unset,
         or any value other than 'false') so the published dylib stays
         byte-identical to a fully-rooted build. Publish with
         `-p:AcaciaRootEngineAssembly=false` to opt INTO narrowing: ILC then
         keeps only the engine IL statically reachable from the rooted game
         assembly. Narrowing is OFF by default because trimming can silently
         drop those FFI/reflection-only paths, so it needs per-project
         validation before it is safe to enable. TrimmerRootAssembly only
         matters under trimming/ILC, so this property is inert for CoreCLR
         publishes. -->
    <TrimmerRootAssembly Include="Acacia.Engine"
                         Condition="'$(AcaciaRootEngineAssembly)' != 'false'" />
  </ItemGroup>
  <ItemGroup Condition="'$(AcaciaNativeAot)' == 'true' And $(RuntimeIdentifier.StartsWith('linux-bionic'))">
    <!-- Raw-bionic NativeAOT (Android): ILC emits a version script, but the
         NDK lld rejects symbols with no assigned version. The undefined-version
         linker flag downgrades that to a warning so the shared library links.
         Android Bionic requires this system-library override. -->
    <LinkerArg Include="-Wl,--undefined-version" />
  </ItemGroup>
  <ItemGroup Condition="'$(AcaciaBrowser)' == 'true' And '$(AcaciaWebBridgeC)' != ''">
    <NativeFileReference Include="$(AcaciaWebBridgeC)" />
  </ItemGroup>
{browser_engine_reference_item}
{extra_compile_item}
  <ItemGroup Condition="'$(AcaciaNativeAot)' != 'true' And '$(AcaciaBrowser)' != 'true'">
    <!-- Directory.Build.props registers the prebuilt generator for IDE use.
         Remove it from CoreCLR builds so the ProjectReference analyzer is not
         loaded alongside the prebuilt DLL. The game props path and output roots
         are global properties on the entry build, so remove them from this
         external analyzer project too. Otherwise it imports the game build
         customizations, analyzes itself, and shares the game's obj tree. -->
    <Analyzer Remove="@(Analyzer-&gt;WithMetadataValue('Filename','Acacia.SourceGenerator'))" />
  </ItemGroup>
  <!-- Add the analyzer reference after NuGet's recursive entry restore has
       collected static ProjectReference items. NuGet discards per-reference
       removal metadata during that walk, so a static analyzer reference would
       still restore under the game's global Directory.Build.props and obj path.
       Restore it explicitly with those globals removed, then let the normal
       project-reference pipeline build it with the same isolation metadata. -->
  <Target Name="AcaciaPrepareSourceGeneratorProjectReference"
          BeforeTargets="AssignProjectConfiguration"
          Condition="'$(AcaciaNativeAot)' != 'true' And '$(AcaciaBrowser)' != 'true'">
    <MSBuild Projects="{generator_csproj}"
             Targets="Restore"
             BuildInParallel="$(BuildInParallel)"
             RemoveProperties="{source_generator_global_properties_to_remove}" />
    <ItemGroup>
      <ProjectReference Include="{generator_csproj}"
                        OutputItemType="Analyzer"
                        ReferenceOutputAssembly="false"
                        SetTargetFramework="TargetFramework=netstandard2.0"
                        GlobalPropertiesToRemove="{source_generator_global_properties_to_remove}" />
    </ItemGroup>
  </Target>
  <ItemGroup Condition="'$(AcaciaNativeAot)' == 'true' Or '$(AcaciaBrowser)' == 'true'">
    <Analyzer Remove="@(Analyzer-&gt;WithMetadataValue('Filename','Acacia.SourceGenerator'))" />
    <Analyzer Include="{generator_dll}" />
  </ItemGroup>
  <!-- A NativeLib=Static publish skips the native link step, so the exact set
       of runtime libraries / Apple frameworks / system libraries the AOT
       compiler resolved never reaches a link line. Record them next to the
       published archive so `acacia build` can hand them to the generated Xcode
       project's linker. -->
  <Target Name="AcaciaWriteIosLinkManifest"
          AfterTargets="IlcCompile;Publish"
          Condition="'$(RuntimeIdentifier)' != '' And $(RuntimeIdentifier.StartsWith('ios'))">
    <ItemGroup>
      <AcaciaIosLinkLine Include="@(NativeLibrary-&gt;'LIB:%(Identity)')" />
      <AcaciaIosLinkLine Include="@(NativeFramework-&gt;'FRAMEWORK:%(Identity)')" />
      <AcaciaIosLinkLine Include="@(NativeSystemLibrary-&gt;'SYSLIB:%(Identity)')" />
    </ItemGroup>
    <WriteLinesToFile File="$(PublishDir)aot-ios-link.manifest"
                      Lines="@(AcaciaIosLinkLine)"
                      Overwrite="true" />
  </Target>
</Project>
"#,
        generator_csproj = generator_csproj.display(),
        generator_dll = generator_dll.display(),
        source_generator_global_properties_to_remove = source_generator_global_properties_to_remove,
        browser_engine_reference_item = browser_engine_reference_item,
        extra_compile_item = extra_compile_item,
    );

    std::fs::write(&targets_path, body)?;
    Ok(InjectedTargets {
        path: Some(targets_path),
    })
}

pub(super) fn msbuild_absolute_path(path: &Path) -> Result<PathBuf, CliError> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    let cwd = std::env::current_dir().map_err(|err| {
        CliError::Other(format!(
            "failed to resolve current directory for MSBuild path {}: {err}",
            path.display()
        ))
    })?;
    Ok(cwd.join(path))
}

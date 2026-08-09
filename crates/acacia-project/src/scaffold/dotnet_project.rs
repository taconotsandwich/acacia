use std::{
    io::Write,
    path::{Path, PathBuf},
};

use super::csharp_project_namespace;
use super::templates::*;
use super::EnginePaths;
use super::ProjectError;

/// Failure resolving which `.csproj` under a project is the *entry* game
/// assembly (the one the engine loads and that emits the runtime bootstrap).
///
/// A game project may be a single entry `.csproj` or an entry plus one or more
/// library `.csproj` files wired via `ProjectReference`. When more than one is
/// present the entry must be named explicitly via `[scripting].entry_assembly`
/// in `acacia.toml`; there is no silent first-match guess.
#[derive(Debug, thiserror::Error)]
pub enum EntryProjectError {
    /// No `.csproj` was found under the scripts directory at all.
    #[error("no C# script project (.csproj) found under {0}")]
    NoCsproj(String),

    /// Multiple `.csproj` files exist but `[scripting].entry_assembly` is unset,
    /// so the entry assembly is ambiguous.
    #[error(
        "multiple C# script projects were found under {dir}, so the entry game \
         assembly is ambiguous. Set `entry_assembly` under [scripting] in acacia.toml \
         to the assembly name of the entry project (the one the engine loads at \
         startup).\ncandidates:\n{list}"
    )]
    Ambiguous { dir: String, list: String },

    /// `[scripting].entry_assembly` is set but no `.csproj` produces that
    /// assembly name.
    #[error(
        "[scripting].entry_assembly = \"{name}\" in acacia.toml does not match the \
         assembly name of any C# script project under {dir}.\ncandidates (assembly \
         name = project):\n{list}"
    )]
    EntryNotFound {
        name: String,
        dir: String,
        list: String,
    },
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Derive the produced assembly name of a `.csproj`: the `<AssemblyName>` value
/// when present, otherwise the file stem. Mirrors the derivation used by the
/// metadata extractor and the runtime host so the same name resolves the entry
/// everywhere.
pub fn csproj_assembly_name(csproj: &Path) -> String {
    let stem = csproj
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("GameAssembly");
    let Ok(text) = std::fs::read_to_string(csproj) else {
        return stem.to_string();
    };
    let Some(start) = text.find("<AssemblyName>") else {
        return stem.to_string();
    };
    let value_start = start + "<AssemblyName>".len();
    let Some(relative_end) = text[value_start..].find("</AssemblyName>") else {
        return stem.to_string();
    };
    let value = text[value_start..value_start + relative_end].trim();
    if value.is_empty() {
        stem.to_string()
    } else {
        value.to_string()
    }
}

/// Recursively collect every `.csproj` under `dir`, skipping build-output and
/// hidden directories (`bin`, `obj`, and any starting with `.`). Deterministic:
/// the result is sorted by path.
pub fn collect_csprojs(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect_csprojs_inner(dir, &mut out);
    out.sort();
    out
}

fn collect_csprojs_inner(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let skip = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n == "bin" || n == "obj" || n.starts_with('.'))
                .unwrap_or(false);
            if !skip {
                collect_csprojs_inner(&path, out);
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some("csproj") {
            out.push(path);
        }
    }
}

/// Resolve the single *entry* game `.csproj` under `scripts_dir`.
///
/// Resolution rules (no silent guessing):
/// - exactly one `.csproj` -> that is the entry, regardless of `entry_assembly`;
/// - multiple `.csproj` + `entry_assembly` set -> the one whose assembly name
///   matches (`EntryNotFound` if none match);
/// - multiple `.csproj` + `entry_assembly` unset -> `Ambiguous` (loud error);
/// - zero `.csproj` -> `NoCsproj` (callers treat this as "no scripts to build").
pub fn resolve_entry_csproj(
    scripts_dir: &Path,
    entry_assembly: Option<&str>,
) -> Result<PathBuf, EntryProjectError> {
    let candidates = collect_csprojs(scripts_dir);
    match candidates.len() {
        0 => Err(EntryProjectError::NoCsproj(
            scripts_dir.display().to_string(),
        )),
        1 => Ok(candidates.into_iter().next().expect("len checked")),
        _ => {
            let format_list = || {
                candidates
                    .iter()
                    .map(|c| format!("  - {} = {}", csproj_assembly_name(c), c.display()))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            match entry_assembly {
                Some(name) => candidates
                    .iter()
                    .find(|c| csproj_assembly_name(c) == name)
                    .cloned()
                    .ok_or_else(|| EntryProjectError::EntryNotFound {
                        name: name.to_string(),
                        dir: scripts_dir.display().to_string(),
                        list: format_list(),
                    }),
                None => Err(EntryProjectError::Ambiguous {
                    dir: scripts_dir.display().to_string(),
                    list: format_list(),
                }),
            }
        }
    }
}

/// Generate `Directory.Build.props` at project root with absolute paths to engine DLLs.
///
/// MSBuild auto-imports `Directory.Build.props` from ancestor directories, so the
/// user's `.csproj` doesn't need an explicit `<Import>`. This is regenerated every
/// time the editor opens a project, so paths are always fresh.
pub fn generate_directory_build_props(
    project_dir: &Path,
    paths: &EnginePaths,
    package_defines: &str,
    entry_csproj: Option<&Path>,
    managed_project_references: &[PathBuf],
) -> Result<(), ProjectError> {
    let engine_path = xml_escape(&paths.engine_dll.to_string_lossy());
    let package_define_property = if package_defines.is_empty() {
        String::new()
    } else {
        format!(
            "\n    <AcaciaEnginePackageDefines>{}</AcaciaEnginePackageDefines>",
            xml_escape(package_defines)
        )
    };
    let script_bin_path = xml_escape(
        &project_dir
            .join(".acacia-cache/scripts/bin")
            .to_string_lossy(),
    );
    let script_obj_path = xml_escape(
        &project_dir
            .join(".acacia-cache/scripts/obj")
            .to_string_lossy(),
    );
    let analyzer_section = match &paths.source_generator_dll {
        Some(p) => format!(
            "\n    <Analyzer Include=\"{}\" />",
            xml_escape(&p.to_string_lossy())
        ),
        None => String::new(),
    };
    let managed_project_reference_section = if managed_project_references.is_empty() {
        String::new()
    } else {
        let references = managed_project_references
            .iter()
            .map(|project| {
                format!(
                    "    <ProjectReference Include=\"{}\" />",
                    xml_escape(&project.to_string_lossy())
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "\n  <ItemGroup Condition=\"'$(AcaciaEntryAssembly)' == 'true'\">\n{references}\n  </ItemGroup>"
        )
    };

    // The IL weave target runs the Acacia weaver over the freshly compiled game
    // assembly. It hooks `AfterTargets="Compile"`, so it sees generated code and
    // runs before the assembly is copied to the output directory or consumed by
    // metadata extraction. It is gated on `AcaciaGameAssembly` (only game
    // assembly is woven), and covers every managed build path -- CLI desktop,
    // release publish, NativeAOT, editor build, and reload rebuilds -- because they
    // all import this generated props.
    //
    // References: the weaver's Cecil resolver is fed `@(ReferencePath)` written to
    // a response file (avoiding command-line length limits). `@(ReferencePath)` is
    // deliberately chosen over `@(ReferencePathWithRefAssemblies)`: it preserves
    // the implementation assemblies (the HintPath'd `Acacia.Engine.dll` and any
    // project outputs), whereas the *WithRefAssemblies variant substitutes
    // metadata-only reference assemblies that lack the member bodies later
    // field-rewriting passes must resolve. For the framework only the ref pack
    // exists at build time regardless, and it carries full type metadata.
    //
    // Incremental builds: `Inputs`/`Outputs` let MSBuild skip the target when both
    // the intermediate assembly and Weaver are unchanged. Including Weaver itself
    // invalidates an old `.acaciaweaved` stamp whenever the tool is rebuilt.
    let weave_target = match &paths.weaver_dll {
        Some(weaver_dll) => format!(
            r#"
  <Target Name="AcaciaResolveDotNetHost">
    <PropertyGroup>
      <AcaciaDotNetHostFileName>dotnet</AcaciaDotNetHostFileName>
      <AcaciaDotNetHostFileName Condition="'$(OS)' == 'Windows_NT'">dotnet.exe</AcaciaDotNetHostFileName>
      <AcaciaDotNetHostPath Condition="'$(DOTNET_HOST_PATH)' != ''">$(DOTNET_HOST_PATH)</AcaciaDotNetHostPath>
      <AcaciaDotNetHostPath Condition="'$(AcaciaDotNetHostPath)' == ''">$([MSBuild]::NormalizePath('$(NetCoreRoot)', '$(AcaciaDotNetHostFileName)'))</AcaciaDotNetHostPath>
    </PropertyGroup>
    <Error Condition="'$(AcaciaDotNetHostPath)' == '' Or !Exists('$(AcaciaDotNetHostPath)')" Text="Acacia could not resolve the active dotnet host used to run the IL weaver." />
  </Target>
  <Target Name="AcaciaWeaveAssembly"
          Condition="'$(AcaciaGameAssembly)' == 'true'"
          AfterTargets="Compile"
          DependsOnTargets="AcaciaResolveDotNetHost"
          Inputs="@(IntermediateAssembly);{weaver_dll}"
          Outputs="@(IntermediateAssembly-&gt;'%(FullPath).acaciaweaved')">
    <WriteLinesToFile File="$(IntermediateOutputPath)acacia-weaver-refs.txt"
                      Lines="@(ReferencePath)"
                      Overwrite="true" />
    <Exec Command="&quot;$(AcaciaDotNetHostPath)&quot; &quot;{weaver_dll}&quot; --assembly &quot;@(IntermediateAssembly-&gt;'%(FullPath)')&quot; --references-file &quot;$(IntermediateOutputPath)acacia-weaver-refs.txt&quot;" />
    <Touch Files="@(IntermediateAssembly-&gt;'%(FullPath).acaciaweaved')" AlwaysCreate="true" />
  </Target>"#,
            weaver_dll = xml_escape(&weaver_dll.to_string_lossy()),
        ),
        None => String::new(),
    };

    // Import-weave target for prebuilt third-party game libraries. A vendor may
    // ship a compiled DLL (referenced via `<Reference><HintPath>`) that was built
    // elsewhere against Acacia.Engine and contains AcaciaScript subclasses. The
    // source generator never ran over it, so it has no `AcaciaGeneratedModule`
    // facade and no script registration, and it never passed the compile-time
    // weave hook above. This target weaves such a reference AT IMPORT.
    //
    // Timing: it hooks `AfterTargets="ResolveAssemblyReferences"`, so it runs once
    // RAR has populated `@(ReferencePath)` but before `FindReferenceAssembliesForReferences`
    // derives the compiler's `/reference` set from it and before copy-local
    // staging -- so the woven copy is what the entry assembly's source generator
    // sees (facade discovery + the ACACIA006 check) and what is bundled and run.
    //
    // The original is never mutated: each qualifying reference is weaved into a
    // content-addressed copy under `obj/.../acacia-imported/<hash>/` (the weaver's
    // own idempotency marker makes cache hits reweave-free), and only
    // `@(ReferencePath)` and `@(ReferenceCopyLocalPaths)` are retargeted to that
    // copy. The authoritative qualification test lives in Weaver. The coarse
    // filter deliberately passes every resolved managed DLL except the engine so
    // transitive loose dependencies that lost their original HintPath metadata
    // cannot appear in the generated bootstrap while being omitted from shipped
    // metadata; framework and unrelated assemblies are excluded by Weaver.
    //
    // NativeAOT/trimming: the woven copy is rooted by assembly name through
    // `@(TrimmerRootAssembly)`, so ILC preserves and AOT-compiles it exactly like
    // the game assemblies (the item is harmlessly ignored on non-trimmed builds).
    //
    // Strong naming: IL rewriting invalidates a strong-name signature, so a signed
    // vendor DLL loses its signature in the woven copy. This is accepted -- strong
    // names are rare in game packages -- and the original on disk is left intact.
    //
    // The target is skipped during design-time builds (the IDE/OmniSharp run RAR
    // but must not spawn the weaver) and the weaver exits non-zero rather than let
    // an unwoven library through, failing the build loudly.
    let import_target = match &paths.weaver_dll {
        Some(weaver_dll) => format!(
            r#"
  <Target Name="AcaciaImportWeaveReferences"
          Condition="'$(AcaciaGameAssembly)' == 'true' And '$(DesignTimeBuild)' != 'true'"
          AfterTargets="ResolveAssemblyReferences"
          DependsOnTargets="AcaciaResolveDotNetHost">
    <Delete Files="$(IntermediateOutputPath)acacia-import-originals.txt;$(IntermediateOutputPath)acacia-import-wovens.txt;$(IntermediateOutputPath)acacia-import-metadata.txt" />
    <ItemGroup>
      <_AcaciaImportCandidate Include="@(ReferencePath)"
          Condition="'%(ReferencePath.Extension)' == '.dll' And '%(ReferencePath.Filename)' != 'Acacia.Engine'" />
    </ItemGroup>
    <WriteLinesToFile File="$(IntermediateOutputPath)acacia-import-candidates.txt"
                      Lines="@(_AcaciaImportCandidate)"
                      Overwrite="true"
                      Condition="'@(_AcaciaImportCandidate)' != ''" />
    <WriteLinesToFile File="$(IntermediateOutputPath)acacia-import-refs.txt"
                      Lines="@(ReferencePath)"
                      Overwrite="true"
                      Condition="'@(_AcaciaImportCandidate)' != ''" />
    <Exec Condition="'@(_AcaciaImportCandidate)' != ''"
          Command="&quot;$(AcaciaDotNetHostPath)&quot; &quot;{weaver_dll}&quot; --import-references --candidates-file &quot;$(IntermediateOutputPath)acacia-import-candidates.txt&quot; --cache-dir &quot;$(IntermediateOutputPath)acacia-imported&quot; --originals-out &quot;$(IntermediateOutputPath)acacia-import-originals.txt&quot; --wovens-out &quot;$(IntermediateOutputPath)acacia-import-wovens.txt&quot; --metadata-out &quot;$(IntermediateOutputPath)acacia-import-metadata.txt&quot; --references-file &quot;$(IntermediateOutputPath)acacia-import-refs.txt&quot;" />
    <ReadLinesFromFile File="$(IntermediateOutputPath)acacia-import-originals.txt">
      <Output TaskParameter="Lines" ItemName="_AcaciaImportOriginal" />
    </ReadLinesFromFile>
    <ReadLinesFromFile File="$(IntermediateOutputPath)acacia-import-wovens.txt">
      <Output TaskParameter="Lines" ItemName="_AcaciaImportWoven" />
    </ReadLinesFromFile>
    <ReadLinesFromFile File="$(IntermediateOutputPath)acacia-import-metadata.txt">
      <Output TaskParameter="Lines" ItemName="_AcaciaImportMetadata" />
    </ReadLinesFromFile>
    <ItemGroup Condition="'@(_AcaciaImportWoven)' != ''">
      <ReferencePath Remove="@(_AcaciaImportOriginal)" />
      <ReferencePath Include="@(_AcaciaImportWoven)" />
      <ReferenceCopyLocalPaths Remove="@(_AcaciaImportOriginal)" />
      <ReferenceCopyLocalPaths Include="@(_AcaciaImportWoven)" />
      <TrimmerRootAssembly Include="@(_AcaciaImportWoven-&gt;'%(Filename)')" />
    </ItemGroup>
  </Target>"#,
            weaver_dll = xml_escape(&weaver_dll.to_string_lossy()),
        ),
        None => String::new(),
    };

    // The Rust build/editor process passes `AcaciaMetadataAssemblyList` for the
    // one active entry build. At the end of that exact Debug/Release/publish
    // graph, record the post-weave entry image, every post-weave ProjectReference,
    // and every import-weave output. Metadata extraction consumes this list
    // directly; it never guesses an obj path or performs a surrogate build.
    //
    // `ReferenceSourceTarget=ProjectReference` excludes framework/analyzer DLLs,
    // while `_AcaciaImportMetadata` contributes every exact-v1 reference the
    // import weaver accepted, whether already current or rewritten into its cache.
    // `AcaciaEntryAssembly` prevents transitive
    // project builds from racing to overwrite the shared list.
    let metadata_target = if paths.weaver_dll.is_some() {
        r#"
  <Target Name="AcaciaWriteMetadataAssemblyList"
          Condition="'$(AcaciaEntryAssembly)' == 'true' And '$(AcaciaMetadataAssemblyList)' != ''"
          AfterTargets="Build">
    <ItemGroup>
      <_AcaciaMetadataAssembly Include="$(TargetPath)" />
      <_AcaciaMetadataAssembly Include="@(ReferencePath)"
          Condition="'%(ReferencePath.ReferenceSourceTarget)' == 'ProjectReference' And '%(ReferencePath.Extension)' == '.dll' And '%(ReferencePath.Filename)' != 'Acacia.Engine'" />
      <_AcaciaMetadataAssembly Include="@(_AcaciaImportMetadata)"
          Condition="'@(_AcaciaImportMetadata)' != ''" />
    </ItemGroup>
    <WriteLinesToFile File="$(AcaciaMetadataAssemblyList)"
                      Lines="@(_AcaciaMetadataAssembly-&gt;'%(FullPath)')"
                      Overwrite="true" />
  </Target>"#
    } else {
        ""
    };

    // Every game csproj under the project root imports this props, so
    // `AcaciaGameAssembly` marks all of them (entry + libraries) for weaving and
    // per-assembly script registration. But only the ENTRY assembly may emit the
    // runtime bootstrap (the FFI exports + module bootstrap); duplicating it in a
    // library assembly breaks NativeAOT linking (duplicate exports) and is wrong
    // regardless. `AcaciaEntryAssembly` is therefore gated to the one project
    // whose full path matches the resolved entry `.csproj`. The exact-path
    // condition is evaluated per-project during the transitive ProjectReference
    // build, so a global `-p:` property (which would propagate to references)
    // is deliberately avoided.
    let entry_assembly_property = match entry_csproj {
        Some(csproj) => {
            let canonical = csproj
                .canonicalize()
                .unwrap_or_else(|_| csproj.to_path_buf());
            format!(
                "\n  <PropertyGroup Condition=\"'$(MSBuildProjectFullPath)' == '{}'\">\n    \
                 <AcaciaEntryAssembly>true</AcaciaEntryAssembly>\n  </PropertyGroup>",
                xml_escape(&canonical.to_string_lossy())
            )
        }
        None => String::new(),
    };

    let content = format!(
        r#"<!-- Auto-generated by Acacia. Do not check into version control. -->
<Project>
  <PropertyGroup>
    <AllowUnsafeBlocks>true</AllowUnsafeBlocks>
    <!-- Mark every game script assembly (entry + ProjectReference libraries) so
         each is IL-woven and emits its per-assembly script registration. The
         entry-only runtime bootstrap is gated separately by AcaciaEntryAssembly
         below. -->
    <AcaciaGameAssembly>true</AcaciaGameAssembly>
    {package_define_property}
  </PropertyGroup>{entry_assembly_property}
  <PropertyGroup Condition="'$(AcaciaEnginePackageDefines)' != ''">
    <DefineConstants>$(DefineConstants);$(AcaciaEnginePackageDefines)</DefineConstants>
  </PropertyGroup>
  <!-- Redirect IL build outputs into .acacia-cache so the project tree stays
       clean for normal C# tooling (IDE, `dotnet build`, metadata reload).
       The `$(MSBuildProjectName)` subfolder keeps the entry and every library
       ProjectReference in separate obj/bin trees: they all import this one props,
       so a shared intermediate path would race on project.assets.json and other
       per-project restore artifacts. -->
  <PropertyGroup>
    <BaseOutputPath>{script_bin_path}/$(MSBuildProjectName)</BaseOutputPath>
    <BaseIntermediateOutputPath>{script_obj_path}/$(MSBuildProjectName)</BaseIntermediateOutputPath>
  </PropertyGroup>
  <ItemGroup>
    <CompilerVisibleProperty Include="AcaciaGameAssembly" />
    <CompilerVisibleProperty Include="AcaciaEntryAssembly" />
    <Reference Include="Acacia.Engine">
      <HintPath>{engine_path}</HintPath>
    </Reference>{analyzer_section}
    <Using Include="System.Numerics" />
  </ItemGroup>{managed_project_reference_section}{weave_target}{import_target}{metadata_target}
</Project>
"#
    );

    std::fs::write(project_dir.join("Directory.Build.props"), content)?;
    Ok(())
}

/// Ensure a project-named `.csproj` exists in `assets/scripts/`. Creates it from
/// the default template if missing. Returns the path to the `.csproj`.
pub fn ensure_csproj(project_dir: &Path, name: &str) -> Result<PathBuf, ProjectError> {
    let scripts_dir = project_dir.join("assets/scripts");
    let namespace = csharp_project_namespace(name);
    let csproj_path = scripts_dir.join(format!("{}.csproj", namespace));
    write_dotnet_global_json(project_dir)?;

    if csproj_path.exists() {
        return Ok(csproj_path);
    }

    std::fs::create_dir_all(&scripts_dir)?;

    std::fs::write(
        &csproj_path,
        DEFAULT_CSPROJ.replace("{namespace}", &namespace),
    )?;

    // Create SampleBehaviour.cs if no .cs files exist yet.
    let has_cs = std::fs::read_dir(&scripts_dir)?
        .flatten()
        .any(|e| e.path().extension().is_some_and(|ext| ext == "cs"));

    if !has_cs {
        std::fs::write(
            scripts_dir.join("SampleBehaviour.cs"),
            DEFAULT_SAMPLE_BEHAVIOUR.replace("{namespace}", &namespace),
        )?;
    }

    Ok(csproj_path)
}

pub fn write_dotnet_global_json(project_dir: &Path) -> Result<(), ProjectError> {
    let path = project_dir.join("global.json");
    match std::fs::read(&path) {
        Ok(contents) if has_pinned_dotnet_sdk_policy(&contents) => return Ok(()),
        Ok(_) => {
            return Err(ProjectError::Other(format!(
                "existing {} does not match Acacia's pinned .NET SDK configuration; expected:\n{}",
                path.display(),
                PINNED_GLOBAL_JSON.trim_end()
            )))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    file.write_all(PINNED_GLOBAL_JSON.as_bytes())?;
    Ok(())
}

/// Generate the project-specific audio bus ID surface from settings/project/audio_mixer.toml.
pub fn generate_project_audio_buses(
    project_dir: &Path,
    namespace: &str,
) -> Result<PathBuf, ProjectError> {
    let config_path = project_dir.join("settings/project/audio_mixer.toml");
    let buses = acacia_bindgen::audio_bus_gen::load_audio_bus_config(&config_path)
        .map_err(|e| ProjectError::Other(e.to_string()))?;
    let csharp = acacia_bindgen::audio_bus_gen::emit_csharp_audio_buses(
        &buses,
        &format!("{namespace}.Scripts"),
        "ProjectAudioBuses",
    )
    .map_err(|e| ProjectError::Other(e.to_string()))?;
    let output_path = project_dir.join("assets/scripts/ProjectAudioBuses.g.cs");
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&output_path, csharp)?;
    Ok(output_path)
}

/// Ensure a `.sln` file exists in the project root. If one already exists it is
/// returned as-is; otherwise a new one is created. Returns the path to the `.sln`.
pub fn ensure_sln(project_dir: &Path, name: &str) -> Result<PathBuf, ProjectError> {
    // Check for any existing .sln file.
    for entry in std::fs::read_dir(project_dir)?.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "sln") {
            return Ok(path);
        }
    }

    let namespace = csharp_project_namespace(name);
    let project_guid = format!("{{{}}}", uuid::Uuid::new_v4().to_string().to_uppercase());
    let sln_content = DEFAULT_SLN
        .replace("{project_guid}", &project_guid)
        .replace("{project_name}", &namespace);
    let sln_name = format!("{}.sln", namespace);
    let sln_path = project_dir.join(&sln_name);
    std::fs::write(&sln_path, sln_content)?;

    Ok(sln_path)
}

#[cfg(test)]
mod entry_resolution_tests {
    use super::*;

    fn write_csproj(dir: &Path, rel: &str, assembly_name: Option<&str>) -> PathBuf {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let body = match assembly_name {
            Some(name) => format!(
                "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    \
                 <AssemblyName>{name}</AssemblyName>\n  </PropertyGroup>\n</Project>\n"
            ),
            None => "<Project Sdk=\"Microsoft.NET.Sdk\"></Project>\n".to_string(),
        };
        std::fs::write(&path, body).unwrap();
        path
    }

    #[test]
    fn single_csproj_is_the_entry_without_setting() {
        let dir = tempfile::tempdir().unwrap();
        let entry = write_csproj(dir.path(), "Game.csproj", Some("GameAssembly"));
        let resolved = resolve_entry_csproj(dir.path(), None).unwrap();
        assert_eq!(resolved, entry);
    }

    #[test]
    fn single_csproj_ignores_mismatched_setting() {
        // With no ambiguity, the sole project is the entry regardless of the
        // (possibly stale) setting.
        let dir = tempfile::tempdir().unwrap();
        let entry = write_csproj(dir.path(), "Game.csproj", Some("GameAssembly"));
        let resolved = resolve_entry_csproj(dir.path(), Some("SomethingElse")).unwrap();
        assert_eq!(resolved, entry);
    }

    #[test]
    fn assembly_name_falls_back_to_file_stem() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_csproj(dir.path(), "MyGame.csproj", None);
        assert_eq!(csproj_assembly_name(&path), "MyGame");
    }

    #[test]
    fn multiple_csprojs_with_matching_setting_resolves_entry() {
        let dir = tempfile::tempdir().unwrap();
        let entry = write_csproj(dir.path(), "Game.csproj", Some("GameAssembly"));
        let _lib = write_csproj(dir.path(), "GameLib/GameLib.csproj", Some("GameLib"));
        let resolved = resolve_entry_csproj(dir.path(), Some("GameAssembly")).unwrap();
        assert_eq!(resolved, entry);
    }

    #[test]
    fn multiple_csprojs_without_setting_is_ambiguous_and_lists_candidates() {
        let dir = tempfile::tempdir().unwrap();
        write_csproj(dir.path(), "Game.csproj", Some("GameAssembly"));
        write_csproj(dir.path(), "GameLib/GameLib.csproj", Some("GameLib"));
        let err = resolve_entry_csproj(dir.path(), None).unwrap_err();
        match &err {
            EntryProjectError::Ambiguous { list, .. } => {
                assert!(list.contains("GameAssembly"), "list was: {list}");
                assert!(list.contains("GameLib"), "list was: {list}");
            }
            other => panic!("expected Ambiguous, got {other:?}"),
        }
        // The rendered message must name the setting to fix it.
        assert!(err.to_string().contains("entry_assembly"));
    }

    #[test]
    fn multiple_csprojs_with_unmatched_setting_errors_with_candidates() {
        let dir = tempfile::tempdir().unwrap();
        write_csproj(dir.path(), "Game.csproj", Some("GameAssembly"));
        write_csproj(dir.path(), "GameLib/GameLib.csproj", Some("GameLib"));
        let err = resolve_entry_csproj(dir.path(), Some("DoesNotExist")).unwrap_err();
        match &err {
            EntryProjectError::EntryNotFound { name, list, .. } => {
                assert_eq!(name, "DoesNotExist");
                assert!(list.contains("GameAssembly") && list.contains("GameLib"));
            }
            other => panic!("expected EntryNotFound, got {other:?}"),
        }
    }

    #[test]
    fn no_csproj_reports_nocsproj() {
        let dir = tempfile::tempdir().unwrap();
        let err = resolve_entry_csproj(dir.path(), None).unwrap_err();
        assert!(matches!(err, EntryProjectError::NoCsproj(_)));
    }

    #[test]
    fn collect_skips_bin_and_obj_dirs() {
        let dir = tempfile::tempdir().unwrap();
        write_csproj(dir.path(), "Game.csproj", Some("GameAssembly"));
        // A stray csproj under bin/obj must never be treated as a candidate.
        write_csproj(dir.path(), "obj/Debug/Game.csproj", Some("GameAssembly"));
        write_csproj(dir.path(), "bin/Game.csproj", Some("GameAssembly"));
        let found = collect_csprojs(dir.path());
        assert_eq!(found.len(), 1, "found: {found:?}");
    }
}

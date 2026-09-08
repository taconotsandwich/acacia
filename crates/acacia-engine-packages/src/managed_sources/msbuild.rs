use crate::{catalog, managed_engine_package_define};

use super::{ManagedProjectSources, CATALOG_PATH};

pub(super) fn build_targets(project: &ManagedProjectSources, catalog_hash: &str) -> String {
    let files = project
        .all_files()
        .into_iter()
        .collect::<Vec<_>>()
        .join(";");
    let excluded = project
        .excluded_directories
        .iter()
        .map(|directory| format!("**/{directory}/**"))
        .collect::<Vec<_>>()
        .join(";");
    let all_defines = catalog()
        .iter()
        .map(|package| managed_engine_package_define(package.id))
        .collect::<Vec<_>>()
        .join(";");
    format!(
        r#"  <PropertyGroup>
    <_AcaciaCatalogPath>$(MSBuildThisFileDirectory)../../../{CATALOG_PATH}</_AcaciaCatalogPath>
    <_AcaciaVerifierProject>$(MSBuildThisFileDirectory)../../../dotnet/Acacia/Engine/PackageSurfaceVerifier/PackageSurfaceVerifier.csproj</_AcaciaVerifierProject>
  </PropertyGroup>
  <ItemGroup>
    <Compile Include="@(_AcaciaPackageSource)" />
    <_AcaciaKnownSource Include="{files}" />
    <ProjectReference Include="$(_AcaciaVerifierProject)" ReferenceOutputAssembly="false" OutputItemType="AcaciaPackageVerifier" Private="false" />
  </ItemGroup>
  <Target Name="AcaciaValidatePackageSources" BeforeTargets="CoreCompile">
    <GetFileHash Files="$(_AcaciaCatalogPath)" Algorithm="SHA256">
      <Output TaskParameter="Items" ItemName="_AcaciaCatalogHash" />
    </GetFileHash>
    <Error Condition="'%(_AcaciaCatalogHash.FileHash)' != '{catalog_hash}'" Text="Managed source catalog changed; run just packages sync --write before compiling." />
    <ItemGroup>
      <_AcaciaUnclassified Include="**/*.cs" Exclude="@(_AcaciaKnownSource);{excluded};$(DefaultItemExcludes);$(DefaultExcludesInProjectFolder)" />
      <_AcaciaMissingOwned Include="@(_AcaciaKnownSource)" Condition="!Exists('%(Identity)')" />
      <_AcaciaUnexpectedCompile Include="@(Compile)" Exclude="@(_AcaciaPackageSource);$(IntermediateOutputPath)**/*.cs" />
      <_AcaciaMissingCompile Include="@(_AcaciaPackageSource)" Exclude="@(Compile)" />
    </ItemGroup>
    <Error Condition="'@(_AcaciaUnclassified)' != ''" Text="Unclassified managed sources: @(_AcaciaUnclassified). Add their package ownership to the managed source catalog." />
    <Error Condition="'@(_AcaciaMissingOwned)' != ''" Text="Missing owned managed sources: @(_AcaciaMissingOwned)." />
    <Error Condition="'@(_AcaciaUnexpectedCompile)' != ''" Text="Sources excluded by the selected packages cannot compile: @(_AcaciaUnexpectedCompile)." />
    <Error Condition="'@(_AcaciaMissingCompile)' != ''" Text="Missing required package compile inputs: @(_AcaciaMissingCompile)." />
    <RemoveDuplicates Inputs="@(Compile)">
      <Output TaskParameter="Filtered" ItemName="_AcaciaDistinctCompile" />
    </RemoveDuplicates>
    <Error Condition="'@(Compile->Count())' != '@(_AcaciaDistinctCompile->Count())'" Text="Repeated managed compile inputs are not allowed." />
  </Target>
  <Target Name="AcaciaValidatePackageSurface" AfterTargets="Build">
    <PropertyGroup>
      <_AcaciaSurfaceInput>$(IntermediateOutputPath)acacia-package-surface</_AcaciaSurfaceInput>
      <_AcaciaDotnet>$(NetCoreRoot)dotnet</_AcaciaDotnet>
      <_AcaciaDotnet Condition="'$(OS)' == 'Windows_NT'">$(NetCoreRoot)dotnet.exe</_AcaciaDotnet>
      <_AcaciaDotnet Condition="'$(DOTNET_HOST_PATH)' != ''">$(DOTNET_HOST_PATH)</_AcaciaDotnet>
    </PropertyGroup>
    <Error Condition="'@(AcaciaPackageVerifier)' == ''" Text="Managed package surface verifier was not built." />
    <WriteLinesToFile File="$(_AcaciaSurfaceInput).all" Lines="@(_AcaciaKnownSource->'%(FullPath)')" Overwrite="true" />
    <WriteLinesToFile File="$(_AcaciaSurfaceInput).selected" Lines="@(_AcaciaPackageSource->'%(FullPath)')" Overwrite="true" />
    <WriteLinesToFile File="$(_AcaciaSurfaceInput).defines" Lines="$(DefineConstants)" Overwrite="true" />
    <WriteLinesToFile File="$(_AcaciaSurfaceInput).all-defines" Lines="{all_defines}" Overwrite="true" />
    <Exec Command="&quot;$(_AcaciaDotnet)&quot; &quot;@(AcaciaPackageVerifier)&quot; &quot;$(TargetPath)&quot; &quot;$(_AcaciaSurfaceInput).all&quot; &quot;$(_AcaciaSurfaceInput).selected&quot; &quot;$(_AcaciaSurfaceInput).defines&quot; &quot;$(_AcaciaSurfaceInput).all-defines&quot;" />
  </Target>
"#
    )
}

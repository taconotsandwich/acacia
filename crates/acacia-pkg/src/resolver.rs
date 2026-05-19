use std::collections::{HashMap, HashSet, VecDeque};

use semver::{Version, VersionReq};

use crate::dependency::PackageDependency;
use crate::error::PkgError;
use crate::local_overrides::LocalOverrides;
use crate::resolved::{ResolvedEntry, ResolvedGraph};

/// Abstraction over version discovery. Implementations fetch available versions
/// for a given package dependency (e.g. from git tags or a registry).
pub trait VersionProvider {
    /// Return available versions for the given package dependency, along with
    /// the commit SHA and source URL string for each version.
    fn available_versions(
        &self,
        name: &str,
        dep: &PackageDependency,
    ) -> Result<Vec<AvailableVersion>, PkgError>;

    /// Read the package manifest (dependencies, engine constraint) for a
    /// specific package at a specific version/commit.
    fn package_dependencies(
        &self,
        name: &str,
        dep: &PackageDependency,
        version: &Version,
    ) -> Result<Vec<(String, PackageDependency)>, PkgError>;

    /// Read the engine constraint for a package at a given version.
    fn engine_constraint(
        &self,
        name: &str,
        dep: &PackageDependency,
        version: &Version,
    ) -> Result<Option<String>, PkgError>;
}

#[derive(Debug, Clone)]
pub struct AvailableVersion {
    pub version: Version,
    pub commit: String,
    pub source: String,
}

/// In-memory version provider for testing. Maps package name to available
/// versions, dependencies, and engine constraints.
#[derive(Default)]
pub struct InMemoryProvider {
    pub versions: HashMap<String, Vec<AvailableVersion>>,
    pub deps: HashMap<(String, Version), Vec<(String, PackageDependency)>>,
    pub engine_constraints: HashMap<(String, Version), String>,
}

impl InMemoryProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_package(
        &mut self,
        name: &str,
        version: Version,
        commit: &str,
        source: &str,
        dependencies: Vec<(String, PackageDependency)>,
        engine_constraint: Option<&str>,
    ) {
        self.versions
            .entry(name.to_string())
            .or_default()
            .push(AvailableVersion {
                version: version.clone(),
                commit: commit.to_string(),
                source: source.to_string(),
            });
        self.deps
            .insert((name.to_string(), version.clone()), dependencies);
        if let Some(ec) = engine_constraint {
            self.engine_constraints
                .insert((name.to_string(), version), ec.to_string());
        }
    }
}

impl VersionProvider for InMemoryProvider {
    fn available_versions(
        &self,
        name: &str,
        _dep: &PackageDependency,
    ) -> Result<Vec<AvailableVersion>, PkgError> {
        self.versions
            .get(name)
            .cloned()
            .ok_or_else(|| PkgError::PackageNotFound(name.to_string()))
    }

    fn package_dependencies(
        &self,
        name: &str,
        _dep: &PackageDependency,
        version: &Version,
    ) -> Result<Vec<(String, PackageDependency)>, PkgError> {
        Ok(self
            .deps
            .get(&(name.to_string(), version.clone()))
            .cloned()
            .unwrap_or_default())
    }

    fn engine_constraint(
        &self,
        name: &str,
        _dep: &PackageDependency,
        version: &Version,
    ) -> Result<Option<String>, PkgError> {
        Ok(self
            .engine_constraints
            .get(&(name.to_string(), version.clone()))
            .cloned())
    }
}

pub struct Resolver<'a> {
    provider: &'a dyn VersionProvider,
    engine_version: Version,
    overrides: &'a LocalOverrides,
}

impl<'a> Resolver<'a> {
    pub fn new(
        provider: &'a dyn VersionProvider,
        engine_version: Version,
        overrides: &'a LocalOverrides,
    ) -> Self {
        Self {
            provider,
            engine_version,
            overrides,
        }
    }

    pub fn resolve(
        &self,
        direct_deps: &HashMap<String, PackageDependency>,
    ) -> Result<ResolvedGraph, PkgError> {
        // Step 1: Collect all requirements by walking the dependency graph.
        // For each package name, collect (requirer, version_req_string, dep).
        let mut requirements: HashMap<String, Vec<(String, String, PackageDependency)>> =
            HashMap::new();
        let mut to_visit: VecDeque<(String, String, PackageDependency)> = VecDeque::new();
        let mut visited: HashSet<String> = HashSet::new();

        for (name, dep) in direct_deps {
            let version_str = self.version_req_string(dep);
            requirements.entry(name.clone()).or_default().push((
                "project".to_string(),
                version_str.clone(),
                dep.clone(),
            ));
            to_visit.push_back((name.clone(), version_str, dep.clone()));
        }

        // BFS to discover transitive deps
        while let Some((name, _version_str, dep)) = to_visit.pop_front() {
            if visited.contains(&name) {
                continue;
            }
            visited.insert(name.clone());

            // Skip local overrides -- no transitive resolution needed
            if self.overrides.get(&name).is_some() || matches!(dep, PackageDependency::Path { .. })
            {
                continue;
            }

            // Resolve the version to get transitive deps
            let available = self.provider.available_versions(&name, &dep)?;
            let version_req = self.parse_version_req(&dep)?;
            let selected = self.select_highest(&available, version_req.as_ref())?;

            let transitive = self
                .provider
                .package_dependencies(&name, &dep, &selected.version)?;
            for (t_name, t_dep) in transitive {
                let t_version_str = self.version_req_string(&t_dep);
                requirements.entry(t_name.clone()).or_default().push((
                    name.clone(),
                    t_version_str.clone(),
                    t_dep.clone(),
                ));
                if !visited.contains(&t_name) {
                    to_visit.push_back((t_name, t_version_str, t_dep));
                }
            }
        }

        // Step 2: For each package, intersect constraints and select a version.
        let mut entries: Vec<ResolvedEntry> = Vec::new();

        for (name, reqs) in &requirements {
            // Local overrides bypass resolution
            if let Some(path) = self.overrides.get(name) {
                entries.push(ResolvedEntry {
                    name: name.clone(),
                    version: Version::new(0, 0, 0),
                    commit: String::new(),
                    source: format!("path {}", path.display()),
                    dependencies: Vec::new(),
                    is_local: true,
                });
                continue;
            }

            // Check if this is a path dep from the direct deps
            if let Some(PackageDependency::Path { path }) = direct_deps.get(name) {
                entries.push(ResolvedEntry {
                    name: name.clone(),
                    version: Version::new(0, 0, 0),
                    commit: String::new(),
                    source: format!("path {}", path.display()),
                    dependencies: Vec::new(),
                    is_local: true,
                });
                continue;
            }

            // Collect all version reqs
            let mut parsed_reqs: Vec<(&str, Option<VersionReq>)> = Vec::new();
            for (requirer, _version_str, dep) in reqs {
                let vr = self.parse_version_req(dep)?;
                parsed_reqs.push((requirer.as_str(), vr));
            }

            // Get available versions from the first dep entry
            let dep = &reqs[0].2;
            let available = self.provider.available_versions(name, dep)?;

            // Find the highest version that satisfies ALL constraints
            let mut candidates: Vec<&AvailableVersion> = available.iter().collect();
            candidates.sort_by(|a, b| b.version.cmp(&a.version));

            let mut selected: Option<&AvailableVersion> = None;
            for candidate in &candidates {
                let satisfies_all = parsed_reqs.iter().all(|(_requirer, vr)| {
                    vr.as_ref()
                        .is_none_or(|req| req.matches(&candidate.version))
                });
                if satisfies_all {
                    selected = Some(candidate);
                    break;
                }
            }

            let selected = match selected {
                Some(s) => s,
                None => {
                    // Find two conflicting requirements for the error message
                    if parsed_reqs.len() >= 2 {
                        return Err(PkgError::VersionConflict {
                            name: name.clone(),
                            requirer_a: reqs[0].0.clone(),
                            range_a: reqs[0].1.clone(),
                            requirer_b: reqs[1].0.clone(),
                            range_b: reqs[1].1.clone(),
                        });
                    }
                    return Err(PkgError::PackageNotFound(name.clone()));
                }
            };

            // Step 5: Engine compatibility
            let engine_constraint =
                self.provider
                    .engine_constraint(name, dep, &selected.version)?;
            if let Some(constraint_str) = &engine_constraint {
                let req = VersionReq::parse(constraint_str).map_err(|_| {
                    PkgError::IncompatibleEngine {
                        name: name.clone(),
                        constraint: constraint_str.clone(),
                        project_version: self.engine_version.to_string(),
                    }
                })?;
                if !req.matches(&self.engine_version) {
                    return Err(PkgError::IncompatibleEngine {
                        name: name.clone(),
                        constraint: constraint_str.clone(),
                        project_version: self.engine_version.to_string(),
                    });
                }
            }

            // Get transitive deps for this entry
            let transitive = self
                .provider
                .package_dependencies(name, dep, &selected.version)?;
            let dep_names: Vec<String> = transitive.into_iter().map(|(n, _)| n).collect();

            entries.push(ResolvedEntry {
                name: name.clone(),
                version: selected.version.clone(),
                commit: selected.commit.clone(),
                source: selected.source.clone(),
                dependencies: dep_names,
                is_local: false,
            });
        }

        // Step 6: Cycle detection (Kahn's algorithm)
        self.detect_cycles(&entries)?;

        Ok(ResolvedGraph { entries })
    }

    fn version_req_string(&self, dep: &PackageDependency) -> String {
        match dep {
            PackageDependency::GitTag { tag, .. } => {
                let v = tag.strip_prefix('v').unwrap_or(tag);
                format!("={v}")
            }
            PackageDependency::GitBranch { .. } | PackageDependency::GitRev { .. } => "*".into(),
            PackageDependency::Path { .. } => "*".into(),
            PackageDependency::Registry { version } => version.clone(),
        }
    }

    fn parse_version_req(&self, dep: &PackageDependency) -> Result<Option<VersionReq>, PkgError> {
        match dep {
            PackageDependency::GitTag { tag, .. } => {
                let v = tag.strip_prefix('v').unwrap_or(tag);
                let req = VersionReq::parse(&format!("={v}"))
                    .map_err(|_| PkgError::PackageNotFound(v.to_string()))?;
                Ok(Some(req))
            }
            PackageDependency::GitBranch { .. } | PackageDependency::GitRev { .. } => Ok(None),
            PackageDependency::Path { .. } => Ok(None),
            PackageDependency::Registry { version } => {
                let req = VersionReq::parse(version)
                    .map_err(|_| PkgError::PackageNotFound(version.clone()))?;
                Ok(Some(req))
            }
        }
    }

    fn select_highest<'b>(
        &self,
        available: &'b [AvailableVersion],
        req: Option<&VersionReq>,
    ) -> Result<&'b AvailableVersion, PkgError> {
        let mut candidates: Vec<&AvailableVersion> = available
            .iter()
            .filter(|v| req.is_none_or(|r| r.matches(&v.version)))
            .collect();
        candidates.sort_by(|a, b| b.version.cmp(&a.version));
        candidates
            .first()
            .copied()
            .ok_or_else(|| PkgError::PackageNotFound("no matching version".to_string()))
    }

    fn detect_cycles(&self, entries: &[ResolvedEntry]) -> Result<(), PkgError> {
        let name_set: HashSet<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        let mut in_degree: HashMap<&str, usize> = HashMap::new();
        let mut adjacency: HashMap<&str, Vec<&str>> = HashMap::new();

        for entry in entries {
            in_degree.entry(entry.name.as_str()).or_insert(0);
            adjacency.entry(entry.name.as_str()).or_default();
            for dep in &entry.dependencies {
                if name_set.contains(dep.as_str()) {
                    adjacency
                        .entry(entry.name.as_str())
                        .or_default()
                        .push(dep.as_str());
                    *in_degree.entry(dep.as_str()).or_insert(0) += 1;
                }
            }
        }

        let mut queue: VecDeque<&str> = VecDeque::new();
        for (&name, &degree) in &in_degree {
            if degree == 0 {
                queue.push_back(name);
            }
        }

        let mut processed = 0;
        while let Some(name) = queue.pop_front() {
            processed += 1;
            if let Some(neighbors) = adjacency.get(name) {
                for &neighbor in neighbors {
                    let degree = in_degree.get_mut(neighbor).unwrap();
                    *degree -= 1;
                    if *degree == 0 {
                        queue.push_back(neighbor);
                    }
                }
            }
        }

        if processed < in_degree.len() {
            // Find cycle path for error message
            let cycle_members: Vec<String> = in_degree
                .iter()
                .filter(|(_, &d)| d > 0)
                .map(|(&n, _)| n.to_string())
                .collect();
            return Err(PkgError::CircularDependency {
                path: cycle_members,
            });
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dependency::PackageDependency;

    fn git_dep(url: &str, tag: &str) -> PackageDependency {
        PackageDependency::GitTag {
            git: url.to_string(),
            tag: tag.to_string(),
        }
    }

    fn registry_dep(version: &str) -> PackageDependency {
        PackageDependency::Registry {
            version: version.to_string(),
        }
    }

    #[test]
    fn diamond_dependency_resolves_to_one_entry() {
        let mut provider = InMemoryProvider::new();
        // D: available at 1.5.0 and 1.8.0
        provider.add_package(
            "D",
            Version::new(1, 5, 0),
            "d150",
            "git+https://example.com/D?tag=v1.5.0",
            vec![],
            Some(">=0.1.0"),
        );
        provider.add_package(
            "D",
            Version::new(1, 8, 0),
            "d180",
            "git+https://example.com/D?tag=v1.8.0",
            vec![],
            Some(">=0.1.0"),
        );
        // B depends on D >=1.0, <2.0
        provider.add_package(
            "B",
            Version::new(1, 0, 0),
            "b100",
            "git+https://example.com/B?tag=v1.0.0",
            vec![("D".into(), registry_dep(">=1.0.0, <2.0.0"))],
            Some(">=0.1.0"),
        );
        // C depends on D >=1.5, <2.0
        provider.add_package(
            "C",
            Version::new(1, 0, 0),
            "c100",
            "git+https://example.com/C?tag=v1.0.0",
            vec![("D".into(), registry_dep(">=1.5.0, <2.0.0"))],
            Some(">=0.1.0"),
        );

        let overrides = LocalOverrides::default();
        let resolver = Resolver::new(&provider, Version::new(0, 1, 0), &overrides);

        let mut deps = HashMap::new();
        deps.insert("B".into(), registry_dep("=1.0.0"));
        deps.insert("C".into(), registry_dep("=1.0.0"));

        let graph = resolver.resolve(&deps).unwrap();

        // D should appear exactly once
        let d_entries: Vec<_> = graph.entries.iter().filter(|e| e.name == "D").collect();
        assert_eq!(d_entries.len(), 1);
        // Should pick 1.8.0 (highest in intersection >=1.5, <2.0)
        assert_eq!(d_entries[0].version, Version::new(1, 8, 0));
    }

    #[test]
    fn conflicting_ranges_produce_version_conflict() {
        let mut provider = InMemoryProvider::new();
        provider.add_package(
            "utils",
            Version::new(1, 0, 0),
            "u100",
            "src",
            vec![],
            Some(">=0.1.0"),
        );
        provider.add_package(
            "utils",
            Version::new(2, 0, 0),
            "u200",
            "src",
            vec![],
            Some(">=0.1.0"),
        );
        // A requires utils >=1.0, <2.0
        provider.add_package(
            "A",
            Version::new(1, 0, 0),
            "a100",
            "src",
            vec![("utils".into(), registry_dep(">=1.0.0, <2.0.0"))],
            Some(">=0.1.0"),
        );
        // B requires utils >=2.0
        provider.add_package(
            "B",
            Version::new(1, 0, 0),
            "b100",
            "src",
            vec![("utils".into(), registry_dep(">=2.0.0"))],
            Some(">=0.1.0"),
        );

        let overrides = LocalOverrides::default();
        let resolver = Resolver::new(&provider, Version::new(0, 1, 0), &overrides);

        let mut deps = HashMap::new();
        deps.insert("A".into(), registry_dep("=1.0.0"));
        deps.insert("B".into(), registry_dep("=1.0.0"));

        let result = resolver.resolve(&deps);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(
            matches!(err, PkgError::VersionConflict { ref name, .. } if name == "utils"),
            "expected VersionConflict, got: {err}"
        );
    }

    #[test]
    fn circular_dependency_detected() {
        let mut provider = InMemoryProvider::new();
        // A depends on B, B depends on A
        provider.add_package(
            "A",
            Version::new(1, 0, 0),
            "a100",
            "src",
            vec![("B".into(), registry_dep("=1.0.0"))],
            Some(">=0.1.0"),
        );
        provider.add_package(
            "B",
            Version::new(1, 0, 0),
            "b100",
            "src",
            vec![("A".into(), registry_dep("=1.0.0"))],
            Some(">=0.1.0"),
        );

        let overrides = LocalOverrides::default();
        let resolver = Resolver::new(&provider, Version::new(0, 1, 0), &overrides);

        let mut deps = HashMap::new();
        deps.insert("A".into(), registry_dep("=1.0.0"));

        let start = std::time::Instant::now();
        let result = resolver.resolve(&deps);
        let elapsed = start.elapsed();

        assert!(result.is_err());
        assert!(
            matches!(result.unwrap_err(), PkgError::CircularDependency { .. }),
            "expected CircularDependency"
        );
        assert!(
            elapsed.as_millis() < 100,
            "cycle detection should complete within 100ms"
        );
    }

    #[test]
    fn engine_incompatibility_rejected() {
        let mut provider = InMemoryProvider::new();
        provider.add_package(
            "pkg",
            Version::new(1, 0, 0),
            "p100",
            "src",
            vec![],
            Some(">=0.2.0"),
        );

        let overrides = LocalOverrides::default();
        let resolver = Resolver::new(&provider, Version::new(0, 1, 0), &overrides);

        let mut deps = HashMap::new();
        deps.insert("pkg".into(), registry_dep("=1.0.0"));

        let result = resolver.resolve(&deps);
        assert!(result.is_err());
        assert!(
            matches!(
                result.unwrap_err(),
                PkgError::IncompatibleEngine {
                    ref name,
                    ref constraint,
                    ref project_version,
                } if name == "pkg" && constraint == ">=0.2.0" && project_version == "0.1.0"
            ),
            "expected IncompatibleEngine"
        );
    }

    #[test]
    fn local_override_bypasses_resolution() {
        let provider = InMemoryProvider::new();
        let mut overrides = LocalOverrides::default();
        overrides
            .overrides
            .insert("pkg".into(), "../local-pkg".into());

        let resolver = Resolver::new(&provider, Version::new(0, 1, 0), &overrides);

        let mut deps = HashMap::new();
        deps.insert("pkg".into(), git_dep("https://example.com/pkg", "v1.0.0"));

        let graph = resolver.resolve(&deps).unwrap();
        assert_eq!(graph.entries.len(), 1);
        assert!(graph.entries[0].is_local);
        assert!(graph.entries[0].source.contains("../local-pkg"));
    }

    #[test]
    fn path_dep_is_local() {
        let provider = InMemoryProvider::new();
        let overrides = LocalOverrides::default();
        let resolver = Resolver::new(&provider, Version::new(0, 1, 0), &overrides);

        let mut deps = HashMap::new();
        deps.insert(
            "local-pkg".into(),
            PackageDependency::Path {
                path: "../local-pkg".into(),
            },
        );

        let graph = resolver.resolve(&deps).unwrap();
        assert_eq!(graph.entries.len(), 1);
        assert!(graph.entries[0].is_local);
    }

    #[test]
    fn selects_highest_version_in_range() {
        let mut provider = InMemoryProvider::new();
        provider.add_package(
            "pkg",
            Version::new(1, 0, 0),
            "p100",
            "src",
            vec![],
            Some(">=0.1.0"),
        );
        provider.add_package(
            "pkg",
            Version::new(1, 5, 0),
            "p150",
            "src",
            vec![],
            Some(">=0.1.0"),
        );
        provider.add_package(
            "pkg",
            Version::new(2, 0, 0),
            "p200",
            "src",
            vec![],
            Some(">=0.1.0"),
        );

        let overrides = LocalOverrides::default();
        let resolver = Resolver::new(&provider, Version::new(0, 1, 0), &overrides);

        let mut deps = HashMap::new();
        deps.insert("pkg".into(), registry_dep(">=1.0.0, <2.0.0"));

        let graph = resolver.resolve(&deps).unwrap();
        let entry = graph.find("pkg").unwrap();
        assert_eq!(entry.version, Version::new(1, 5, 0));
    }
}

use std::collections::{HashMap, HashSet, VecDeque};

use semver::{Version, VersionReq};

use crate::dependency::PackageDependency;
use crate::error::PkgError;
use crate::local_overrides::LocalOverrides;
use crate::resolved::{ResolvedEntry, ResolvedGraph};

/// Abstraction over version discovery. Implementations fetch available versions
/// for a given package dependency (e.g. from git tags or a registry).
pub trait VersionProvider {
    fn preflight(&self, _direct_deps: &HashMap<String, PackageDependency>) -> Result<(), PkgError> {
        Ok(())
    }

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
        self.provider.preflight(direct_deps)?;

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

    fn find_cycle<'b>(
        current: &'b str,
        adjacency: &HashMap<&'b str, Vec<&'b str>>,
        residual: &HashSet<&'b str>,
        active: &mut HashMap<&'b str, usize>,
        complete: &mut HashSet<&'b str>,
        walk: &mut Vec<&'b str>,
    ) -> Option<Vec<String>> {
        if complete.contains(current) {
            return None;
        }

        active.insert(current, walk.len());
        walk.push(current);

        let mut neighbors: Vec<&str> = adjacency
            .get(current)
            .into_iter()
            .flatten()
            .copied()
            .filter(|neighbor| residual.contains(neighbor))
            .collect();
        neighbors.sort_unstable();

        for neighbor in neighbors {
            if let Some(&cycle_start) = active.get(neighbor) {
                let mut cycle: Vec<String> = walk[cycle_start..]
                    .iter()
                    .map(|name| (*name).to_string())
                    .collect();
                cycle.push(neighbor.to_string());
                return Some(cycle);
            }

            if let Some(cycle) =
                Self::find_cycle(neighbor, adjacency, residual, active, complete, walk)
            {
                return Some(cycle);
            }
        }

        walk.pop();
        active.remove(current);
        complete.insert(current);
        None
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
            let mut residual: Vec<&str> = in_degree
                .iter()
                .filter(|&(_, &d)| d > 0)
                .map(|(&name, _)| name)
                .collect();
            residual.sort_unstable();

            let residual_set: HashSet<&str> = residual.iter().copied().collect();
            let mut active = HashMap::new();
            let mut complete = HashSet::new();
            let mut walk = Vec::new();

            for start in residual {
                if let Some(path) = Self::find_cycle(
                    start,
                    &adjacency,
                    &residual_set,
                    &mut active,
                    &mut complete,
                    &mut walk,
                ) {
                    return Err(PkgError::CircularDependency { path });
                }
            }

            // Kahn's residual subgraph always contains a directed cycle, but a
            // resolver must not panic on an unexpected graph: fall back to the
            // residual member list rather than aborting the process.
            let mut path: Vec<String> = residual_set
                .iter()
                .map(|name| (*name).to_string())
                .collect();
            path.sort();
            return Err(PkgError::CircularDependency { path });
        }

        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/resolver/mod.rs"]
mod tests;

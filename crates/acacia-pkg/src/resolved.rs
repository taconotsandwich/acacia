use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct ResolvedGraph {
    pub entries: Vec<ResolvedEntry>,
}

#[derive(Debug, Clone)]
pub struct ResolvedEntry {
    pub name: String,
    pub version: semver::Version,
    pub commit: String,
    pub source: String,
    pub dependencies: Vec<String>,
    pub is_local: bool,
}

impl ResolvedGraph {
    pub fn find(&self, name: &str) -> Option<&ResolvedEntry> {
        self.entries.iter().find(|e| e.name == name)
    }

    pub fn names(&self) -> Vec<&str> {
        self.entries.iter().map(|e| e.name.as_str()).collect()
    }

    pub fn to_map(&self) -> HashMap<&str, &ResolvedEntry> {
        self.entries.iter().map(|e| (e.name.as_str(), e)).collect()
    }
}

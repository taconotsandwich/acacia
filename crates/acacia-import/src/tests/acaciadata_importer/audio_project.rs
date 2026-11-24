//! A project of audio documents imported as the pipeline imports them: each
//! analyzed against every asset of the project, and executed with the objects
//! its dependencies imported to.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAnalysis, ImportAssetDependency, ImporterSettings,
    hash_file,
};

use super::*;

pub(super) struct Project {
    dir: tempfile::TempDir,
    ids: BTreeMap<String, AssetId>,
    objects: HashMap<AssetId, PathBuf>,
}

impl Project {
    /// The project of `sources`, by file name below its asset root.
    pub(super) fn new<'a>(sources: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut project = Self {
            dir: tempfile::tempdir().unwrap(),
            ids: BTreeMap::new(),
            objects: HashMap::new(),
        };
        for (name, text) in sources {
            fs::write(project.path(name), text).unwrap();
            project.ids.insert(name.to_owned(), AssetId::new());
        }
        project
    }

    pub(super) fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// An asset another importer imported to `object`, such as a clip.
    pub(super) fn imported(&mut self, name: &str, object: &[u8]) {
        let path = self.dir.path().join(format!("{name}.object"));
        fs::write(&path, object).unwrap();
        let id = AssetId::new();
        self.ids.insert(name.to_owned(), id);
        self.objects.insert(id, path);
    }

    /// Analyze `name` against every asset of the project.
    pub(super) fn analyze(&self, name: &str) -> Result<ImportAnalysis, AssetRegistryError> {
        let keys = self
            .ids
            .iter()
            .map(|(name, id)| (AssetKey::project(format!("assets/{name}")).unwrap(), *id))
            .collect();
        let request = ImportAnalyzeRequest::new(
            self.ids[name],
            AssetKey::project(format!("assets/{name}")).unwrap(),
            self.path(name).to_str().unwrap(),
            self.dir.path().to_str().unwrap(),
            ImporterSettings::empty(),
            Default::default(),
            keys,
        )
        .unwrap();
        importer().analyze(&request)
    }

    /// Analyze then execute `name`, with the objects of the dependencies that
    /// have imported, and keep its object for the documents that name it.
    pub(super) fn import(&mut self, name: &str) -> Result<Vec<u8>, AssetRegistryError> {
        let analysis = self.analyze(name)?;
        let mut references = HashMap::<AssetId, Vec<String>>::new();
        for (reference, id) in analysis.resolved_asset_references() {
            references.entry(*id).or_default().push(reference.clone());
        }
        let mut objects = HashMap::new();
        let mut dependencies = Vec::new();
        for id in analysis.asset_dependencies() {
            let object = self.objects.get(id);
            if let Some(object) = object {
                objects.insert(*id, object.clone());
            }
            let digest = object.map(|object| hash_file(object).unwrap());
            let named = references.remove(id).unwrap_or_default();
            dependencies.push(ImportAssetDependency::new(*id, digest, named).unwrap());
        }
        let id = self.ids[name];
        let base = acacia_import_test_support::requests::execute_request(
            id,
            self.path(name).to_str().unwrap(),
            self.dir.path().join("cache").to_str().unwrap(),
            ImporterSettings::empty(),
        );
        let identity = ImportActionIdentity::new(
            base.identity().primary().clone(),
            Vec::new(),
            dependencies,
            base.settings().clone(),
            base.target().clone(),
            base.importer().clone(),
        )
        .unwrap();
        let request = ImportExecuteRequest::new(
            identity,
            base.source_path(),
            base.output_dir(),
            base.asset_root(),
        )
        .unwrap()
        .with_dependency_objects(objects)
        .unwrap();
        let result = importer().execute(&request, &mut ())?;
        let object = PathBuf::from(&result.outputs[0].output_path);
        let bytes = fs::read(&object).unwrap();
        self.objects.insert(id, object);
        Ok(bytes)
    }

    /// Import every document but `refused` that imports, each after the
    /// documents it names: a pass imports what the passes before allow.
    pub(super) fn import_all_but(&mut self, refused: &str) {
        let mut waiting = self
            .ids
            .keys()
            .filter(|name| *name != refused && name.ends_with(".acaciadata"))
            .cloned()
            .collect::<Vec<_>>();
        loop {
            let before = waiting.len();
            waiting.retain(|name| {
                let named = self.analyze(name).map(|analysis| {
                    analysis
                        .asset_dependencies()
                        .iter()
                        .all(|id| self.objects.contains_key(id))
                });
                !(matches!(named, Ok(true)) && self.import(name).is_ok())
            });
            if waiting.len() == before {
                return;
            }
        }
    }
}

fn importer() -> AcaciaDataImporter {
    AcaciaDataImporter::test_with_packages(false, false, false, false, true)
}

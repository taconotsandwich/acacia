mod data_references {
    use super::*;

    /// A project with an empty `assets` folder and a service over it. The
    /// service drops before the folder it imports.
    struct DataProject {
        service: ProjectImportService,
        root: PathBuf,
        _project: tempfile::TempDir,
    }

    impl DataProject {
        fn new() -> Self {
            let project = tempfile::tempdir().expect("project tempdir");
            let root = project.path().canonicalize().expect("canonical project");
            std::fs::create_dir(root.join("assets")).expect("create assets");
            let service = fixture_service_with_packages(&root, [], WorkerPoolConfig::default());
            Self {
                service,
                root,
                _project: project,
            }
        }

        fn write(&self, name: &str, contents: &str) {
            std::fs::write(self.root.join("assets").join(name), contents).expect("write source");
        }

        /// Writes a data asset of `type_name` with `fields` after its header.
        fn write_data(&self, name: &str, type_name: &str, fields: &str) {
            self.write(name, &format!("type = \"{type_name}\"\n{fields}"));
        }

        fn store(&self) -> ProjectImportStore {
            ProjectImportStore::open(&self.root).expect("open import store")
        }

        fn id(&self, name: &str) -> AssetId {
            self.store()
                .registry()
                .lookup_by_path(&format!("assets/{name}"))
                .expect("registered source")
                .id()
        }

        fn source_key(&self, name: &str) -> acacia_asset::AssetKey {
            self.store()
                .registry()
                .lookup_by_path(&format!("assets/{name}"))
                .expect("registered source")
                .key()
                .clone()
        }

        fn dependents_of(&self, id: AssetId) -> Vec<AssetId> {
            let store = self.store();
            store
                .manifest(&ImportTarget::default())
                .expect("default target manifest")
                .dependents_of(id)
        }
    }

    #[test]
    fn two_data_assets_that_reference_each_other_import_and_each_is_a_dependent_of_the_other() {
        let project = DataProject::new();
        project.write_data("quest.acaciadata", "QuestData", "");
        project.write_data("journal.acaciadata", "JournalData", "");
        project.service.import_all().expect("import the data assets");
        let quest = project.id("quest.acaciadata");
        let journal = project.id("journal.acaciadata");

        project.write_data("quest.acaciadata", "QuestData", &format!("journal = \"{journal}\"\n"));
        project.write_data("journal.acaciadata", "JournalData", &format!("quest = \"{quest}\"\n"));
        project
            .service
            .import_all()
            .expect("two data assets that name each other import");

        assert_eq!(project.dependents_of(quest), [journal]);
        assert_eq!(project.dependents_of(journal), [quest]);
        let store = project.store();
        let manifest = store
            .manifest(&ImportTarget::default())
            .expect("default target manifest");
        assert_eq!(
            manifest.dependent_sources_of(quest),
            [project.source_key("journal.acaciadata")]
        );
        assert!(manifest.dependencies_of(quest).is_empty());
        assert!(manifest.dependencies_of(journal).is_empty());
    }

    #[test]
    fn a_data_asset_naming_an_id_no_asset_has_imports_and_is_a_dependent_of_the_asset_it_names() {
        let project = DataProject::new();
        project.write("notes.txt", "notes");
        project.write_data("quest.acaciadata", "QuestData", "");
        project.service.import_all().expect("import the sources");
        let notes = project.id("notes.txt");
        let quest = project.id("quest.acaciadata");

        let missing = AssetId::new();
        project.write_data(
            "quest.acaciadata",
            "QuestData",
            &format!("notes = \"{notes}\"\ngone = \"{missing}\"\n"),
        );
        project
            .service
            .import_all()
            .expect("an id that names no asset does not fail the import");

        assert_eq!(project.dependents_of(notes), [quest]);
    }

    #[test]
    fn a_reference_does_not_order_the_import_batch() {
        let project = DataProject::new();
        project.write_data("a-quest.acaciadata", "QuestData", "");
        project.write_data("z-journal.acaciadata", "JournalData", "");
        project.service.import_all().expect("import the data assets");
        let quest = project.id("a-quest.acaciadata");
        let journal = project.id("z-journal.acaciadata");

        // The second round plans from a record that already names the journal.
        for title in ["first", "second"] {
            project.write_data(
                "a-quest.acaciadata",
                "QuestData",
                &format!("title = \"{title}\"\njournal = \"{journal}\"\n"),
            );
            project.write_data("z-journal.acaciadata", "JournalData", &format!("title = \"{title}\"\n"));
            let outcomes = project.service.import_all().expect("import the changed data assets");

            assert_eq!(
                outcomes
                    .iter()
                    .map(|outcome| outcome.source_path.as_str())
                    .collect::<Vec<_>>(),
                ["a-quest.acaciadata", "z-journal.acaciadata"],
                "the quest imports before the journal it names"
            );
        }
        assert_eq!(project.dependents_of(journal), [quest]);
    }
}

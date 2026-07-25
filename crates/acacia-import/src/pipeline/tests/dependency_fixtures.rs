type ExecutionCounts = Arc<Mutex<HashMap<String, usize>>>;

fn dependency_analysis(
    request: &ImportAnalyzeRequest,
    action_variant: String,
    dependency_reference: Option<&str>,
) -> Result<ImportAnalysis, AssetRegistryError> {
    let analysis = ImportAnalysis::new(action_variant)?;
    match dependency_reference {
        Some(reference) => {
            Ok(analysis.with_resolved_asset_references(request, [reference])?)
        }
        None => Ok(analysis),
    }
}

fn test_source_file_name(source_path: &str) -> Result<&str, AssetRegistryError> {
    Path::new(source_path)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AssetRegistryError::Import("test source has no file name".to_string()))
}

struct AggregateOrderImporter {
    latest_outputs: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

impl AggregateOrderImporter {
    fn new() -> Self {
        Self {
            latest_outputs: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

impl Importer for AggregateOrderImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "test-aggregate-order",
            "v1",
            "acacia-core",
            ["order"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let dependency = aggregate_order_dependency(test_source_file_name(
            request.source_path(),
        )?)?;
        dependency_analysis(
            request,
            self.metadata().algorithm_version,
            dependency,
        )
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(ctx.source_path());
        let file_name = test_source_file_name(ctx.source_path())?;
        let dependency = aggregate_order_dependency(file_name)?
            .map(|reference| required_asset_reference(ctx, reference))
            .transpose()?;
        let payload = match file_name {
            "z-upstream.order" => fs::read(source)?,
            "b-middle.order" => {
                let upstream = self
                    .latest_outputs
                    .lock()
                    .expect("latest output lock")
                    .get("z-upstream.order")
                    .cloned()
                    .unwrap_or_else(|| b"missing-upstream".to_vec());
                [b"middle:".as_slice(), upstream.as_slice()].concat()
            }
            "a-downstream.order" => {
                let middle = self
                    .latest_outputs
                    .lock()
                    .expect("latest output lock")
                    .get("b-middle.order")
                    .cloned()
                    .unwrap_or_else(|| b"missing-middle".to_vec());
                [b"downstream:".as_slice(), middle.as_slice()].concat()
            }
            _ => unreachable!("aggregate-order dependency validation rejected source"),
        };
        self.latest_outputs
            .lock()
            .expect("latest output lock")
            .insert(file_name.to_string(), payload.clone());

        let output_path = ctx.output_path(ctx.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &payload)?;
        Ok(ImportResult::single(
            ctx.asset_id(),
            "AggregateOrderAsset",
            output_path,
            dependency.into_iter().collect(),
        ))
    }
}

fn aggregate_order_dependency(
    file_name: &str,
) -> Result<Option<&'static str>, AssetRegistryError> {
    match file_name {
        "z-upstream.order" => Ok(None),
        "b-middle.order" => Ok(Some("project://assets/z-upstream.order")),
        "a-downstream.order" => Ok(Some("project://assets/b-middle.order")),
        other => Err(AssetRegistryError::Import(format!(
            "unexpected aggregate-order source: {other}"
        ))),
    }
}

struct DependencyChainImporter {
    executions: ExecutionCounts,
}

impl DependencyChainImporter {
    fn new() -> (Self, ExecutionCounts) {
        let executions = Arc::new(Mutex::new(HashMap::new()));
        (
            Self {
                executions: Arc::clone(&executions),
            },
            executions,
        )
    }
}

impl Importer for DependencyChainImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-dependency-chain", &["chain"])
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let dependency = dependency_chain_dependency(test_source_file_name(
            request.source_path(),
        )?)?;
        dependency_analysis(
            request,
            self.metadata().algorithm_version,
            dependency,
        )
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let file_name = test_source_file_name(ctx.source_path())?;
        *self
            .executions
            .lock()
            .expect("execution counter lock")
            .entry(file_name.to_string())
            .or_default() += 1;

        let leaf_value = dependency_leaf_value(ctx)?;
        let dependency = dependency_chain_dependency(file_name)?
            .map(|reference| required_asset_reference(ctx, reference))
            .transpose()?;
        let payload = match file_name {
            "c-leaf.chain" => leaf_value,
            "b-middle.chain" => {
                [b"middle:".as_slice(), leaf_value.as_slice()].concat()
            }
            "a-root.chain" => {
                [b"root:".as_slice(), leaf_value.as_slice()].concat()
            }
            _ => unreachable!("dependency-chain validation rejected source"),
        };

        let output_path = ctx.output_path(ctx.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &payload)?;
        Ok(ImportResult::single(
            ctx.asset_id(),
            "ChainAsset",
            output_path,
            dependency.into_iter().collect(),
        ))
    }
}

fn dependency_chain_dependency(
    file_name: &str,
) -> Result<Option<&'static str>, AssetRegistryError> {
    match file_name {
        "c-leaf.chain" => Ok(None),
        "b-middle.chain" => Ok(Some("project://assets/c-leaf.chain")),
        "a-root.chain" => Ok(Some("project://assets/b-middle.chain")),
        other => Err(AssetRegistryError::Import(format!(
            "unexpected dependency-chain source: {other}"
        ))),
    }
}

struct DependencyCycleImporter {
    executions: ExecutionCounts,
}

impl DependencyCycleImporter {
    fn new() -> (Self, ExecutionCounts) {
        let executions = Arc::new(Mutex::new(HashMap::new()));
        (
            Self {
                executions: Arc::clone(&executions),
            },
            executions,
        )
    }
}

impl Importer for DependencyCycleImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-dependency-cycle", &["cycle"])
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let dependency = dependency_cycle_reference(test_source_file_name(
            request.source_path(),
        )?)?;
        dependency_analysis(
            request,
            self.metadata().algorithm_version,
            Some(dependency),
        )
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(ctx.source_path());
        let file_name = test_source_file_name(ctx.source_path())?;
        let execution = {
            let mut executions = self.executions.lock().expect("execution counter lock");
            let execution = executions.entry(file_name.to_string()).or_default();
            *execution += 1;
            *execution
        };

        let dependency =
            required_asset_reference(ctx, dependency_cycle_reference(file_name)?)?;
        let mut payload = fs::read(source)?;
        payload.extend_from_slice(format!(":execution-{execution}").as_bytes());
        let output_path = ctx.output_path(ctx.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &payload)?;
        Ok(ImportResult::single(
            ctx.asset_id(),
            "CycleAsset",
            output_path,
            vec![dependency],
        ))
    }
}

fn dependency_cycle_reference(
    file_name: &str,
) -> Result<&'static str, AssetRegistryError> {
    match file_name {
        "a-first.cycle" => Ok("project://assets/z-last.cycle"),
        "z-last.cycle" => Ok("project://assets/a-first.cycle"),
        other => Err(AssetRegistryError::Import(format!(
            "unexpected dependency-cycle source: {other}"
        ))),
    }
}

fn dependency_leaf_value(ctx: &ImportExecuteRequest) -> Result<Vec<u8>, AssetRegistryError> {
    let bytes = fs::read(Path::new(ctx.asset_root()).join("c-leaf.chain"))?;
    if bytes.starts_with(b"same:") {
        Ok(b"same".to_vec())
    } else {
        Ok(bytes)
    }
}

fn required_asset_reference(
    ctx: &ImportExecuteRequest,
    reference: &str,
) -> Result<acacia_core::AssetId, AssetRegistryError> {
    ctx.resolve_asset_reference(reference).ok_or_else(|| {
        AssetRegistryError::Import(format!("test dependency did not resolve: {reference}"))
    })
}

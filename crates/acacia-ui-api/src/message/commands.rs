use crate::*;
impl UiMessage<'_> {
    /// Validate the complete batch and every nested arena reference before execution.
    pub fn presentation_commands(&self) -> Result<Vec<UiPresentationCommand>, AbiDecodeError> {
        if self.header().root_kind != UiMessageRootKind::PresentationCommands {
            return Err(AbiDecodeError::MalformedHeader {
                reason: "expected presentation commands",
            });
        }
        let root = self.root::<UiPresentationCommands>()?;
        if root.commands.count() > UI_ABI_MAX_COMMAND_COUNT {
            return Err(AbiDecodeError::LimitExceeded {
                what: "commands",
                count: root.commands.count() as u64,
                limit: UI_ABI_MAX_COMMAND_COUNT,
            });
        }
        let commands = self.list(root.commands)?;
        let mut identities = std::collections::HashSet::new();
        for command in &commands {
            let id = command.command()?.value();
            if id == 0 || !identities.insert(id) {
                return Err(AbiDecodeError::MalformedHeader {
                    reason: "command identities must be nonzero and unique",
                });
            }
            self.command_references(command.data()?)?;
        }
        Ok(commands)
    }

    fn command_references(&self, command: UiPresentationCommandData) -> Result<(), AbiDecodeError> {
        use UiPresentationCommandData as C;
        match command {
            C::TryGetTreeExpanded(a) => self.key(a.key)?,
            C::TrySetTreeExpanded(a) => self.key(a.key)?,
            C::TryFocusCollectionItem(a) => {
                self.key(a.key)?;
                self.string(a.local_id)?;
            }
            C::TrySetClass(a) => {
                self.string(a.class)?;
            }
            C::TryReplaceSelection(a) => {
                self.string(a.text)?;
            }
            C::WriteControlProperty(a) => self.property(a.value)?,
            C::TrySetBinding(a) => self.value(a.value)?,
            C::ApplyBindings(a) => {
                for update in self.list(a.updates)? {
                    self.value(update.value)?;
                }
            }
            C::ReplaceCollection(a) => {
                for record in self.list(a.records)? {
                    self.record(record)?;
                }
            }
            C::ReplaceDrawList(a) => {
                for record in self.list(a.records)? {
                    self.string(record.data)?;
                }
            }
            C::ApplyCollectionDiff(a) => {
                for change in self.list(a.changes)? {
                    match change.data()? {
                        UiCollectionChangeData::Insert(a) => {
                            self.optional_key(a.after_key)?;
                            self.record(a.record)?;
                        }
                        UiCollectionChangeData::Update(a) => {
                            self.key(a.key)?;
                            self.fields(a.fields)?;
                        }
                        UiCollectionChangeData::Move(a) => {
                            self.key(a.key)?;
                            self.optional_key(a.after_key)?;
                        }
                        UiCollectionChangeData::Remove(key) => self.key(key)?,
                        UiCollectionChangeData::Clear => {}
                    }
                }
            }
            C::TryFindElement(a) => {
                self.string(a.authored_id)?;
            }
            C::TryFindCollectionItem(a) => {
                self.key(a.key)?;
                self.string(a.authored_id)?;
            }
            C::ResolveState(a) => {
                self.string(a.name)?;
            }
            C::FindAll(a) => {
                self.string(a.selector)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn key(&self, key: UiCollectionKey) -> Result<(), AbiDecodeError> {
        self.string(key.text).map(|_| ())
    }

    fn optional_key(&self, key: UiOptionCollectionKey) -> Result<(), AbiDecodeError> {
        if let Some(key) = key.get() {
            self.key(key)?;
        }
        Ok(())
    }

    fn value(&self, value: UiValue) -> Result<(), AbiDecodeError> {
        match value.data()? {
            UiValueData::Text(text) => {
                self.string(text)?;
            }
            UiValueData::CollectionKey(key) => self.key(key)?,
            UiValueData::CollectionKeys(keys) => {
                for key in self.list(keys)? {
                    self.key(key)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn fields(&self, fields: UiSliceRef<UiCollectionFieldValue>) -> Result<(), AbiDecodeError> {
        for field in self.list(fields)? {
            self.value(field.value)?;
        }
        Ok(())
    }

    fn record(&self, record: UiCollectionRecord) -> Result<(), AbiDecodeError> {
        self.key(record.key)?;
        self.optional_key(record.parent)?;
        self.fields(record.fields)
    }

    fn property(&self, value: UiPropertyValue) -> Result<(), AbiDecodeError> {
        use UiPropertyValueData as S;
        match value.data()? {
            S::String(text) => {
                self.string(text)?;
            }
            S::TrackList(list) => {
                self.list(list)?;
            }
            S::TransformList(list) => {
                self.list(list.operations)?;
            }
            S::ShadowList(list) => {
                self.list(list)?;
            }
            S::Gradient(gradient) => {
                self.list(gradient.stops)?;
            }
            S::ClipPath(clip) => {
                if let UiClipPathData::Polygon(polygon) = clip.data()? {
                    self.list(polygon.points)?;
                }
            }
            S::FilterList(list) => {
                self.list(list.items)?;
            }
            S::TimingFunctionList(list) => {
                self.list(list)?;
            }
            S::PropertyIdList(list) => {
                self.list(list)?;
            }
            S::AnimationNameList(list) => {
                for name in self.list(list)? {
                    self.string(name)?;
                }
            }
            S::CollectionKey(key) => self.key(key)?,
            S::CollectionKeyList(keys) => {
                for key in self.list(keys)? {
                    self.key(key)?;
                }
            }
            S::Range(range) => {
                self.string(range.class)?;
            }
            S::RangeList(ranges) => {
                for range in self.list(ranges)? {
                    self.string(range.class)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

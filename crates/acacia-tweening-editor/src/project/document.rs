use acacia_tween::TweenClip;
use serde_json::Value;

use super::{EditorProjectError, invalid};

/// An editor view of the runtime's versioned format. Every mutation is validated
/// by TweenClip before the enclosing asset transaction can commit it.
pub(super) struct TweenDocument {
    root: Value,
}

impl TweenDocument {
    pub fn subtree(&self, root: usize) -> Result<TweenClip, EditorProjectError> {
        self.node(root)?;
        let mut remap = vec![None; self.nodes().len()];
        let mut nodes = Vec::new();
        for (index, item) in self.nodes().iter().enumerate().skip(root) {
            let parent = parent_index(item).and_then(|i| remap[i]);
            if index == root || parent.is_some() {
                let mut item = item.clone();
                item["parent"] = parent.map_or((-1).into(), Value::from);
                if index == root {
                    item["at"] = 0.into();
                }
                remap[index] = Some(nodes.len());
                nodes.push(item);
            }
        }
        let bytes = serde_json::to_vec(&serde_json::json!({
            "version": acacia_tween::wire::TWEEN_CLIP_VERSION,
            "nodes": nodes,
        }))
        .map_err(invalid)?;
        acacia_tween::engine::clip_deserialize(&bytes).map_err(invalid)
    }

    pub fn read(bytes: &[u8]) -> Result<Self, EditorProjectError> {
        acacia_tween::engine::clip_deserialize(bytes).map_err(invalid)?;
        let root = serde_json::from_slice(bytes).map_err(invalid)?;
        Ok(Self { root })
    }

    pub fn encode(&self) -> Result<Vec<u8>, EditorProjectError> {
        self.clip()?;
        serde_json::to_vec_pretty(&self.root).map_err(invalid)
    }

    pub fn nodes(&self) -> &[Value] {
        self.root["nodes"].as_array().expect("validated node list")
    }

    fn nodes_mut(&mut self) -> &mut Vec<Value> {
        self.root["nodes"].as_array_mut().expect("validated node list")
    }

    fn node(&self, node: usize) -> Result<&Value, EditorProjectError> {
        self.nodes().get(node).ok_or_else(|| invalid("clip no longer exists"))
    }

    fn sequence(&self, node: usize) -> Result<(), EditorProjectError> {
        if self.node(node)?["kind"] == 3 {
            Ok(())
        } else {
            Err(invalid("only a sequence can contain another clip"))
        }
    }

    pub fn insert(&mut self, parent: usize, at: f64, clip: &TweenClip) -> Result<usize, EditorProjectError> {
        self.sequence(parent)?;
        require_time(at)?;
        let inserted = Self::read(&acacia_tween::engine::clip_serialize(clip).map_err(invalid)?)?;
        let offset = self.nodes().len();
        if offset + inserted.nodes().len() > 65_536 {
            return Err(invalid("clip graph exceeds the runtime node limit"));
        }
        for (index, mut node) in inserted.nodes().iter().cloned().enumerate() {
            node["parent"] = if index == 0 {
                parent.into()
            } else {
                (offset + parent_index(&node).expect("non-root parent")).into()
            };
            if index == 0 {
                node["at"] = at.into();
            }
            self.nodes_mut().push(node);
        }
        // The wire decoder requires parents before children, but sibling order
        // need not be depth first. Preserve indices of every existing node.
        Ok(offset)
    }

    pub fn remove(&mut self, node: usize) -> Result<(), EditorProjectError> {
        self.node(node)?;
        if node == 0 {
            return Err(invalid("the root clip cannot be removed"));
        }
        let mut removed = vec![false; self.nodes().len()];
        removed[node] = true;
        for (index, item) in self.nodes().iter().enumerate().skip(node + 1) {
            removed[index] = removed[parent_index(item).expect("non-root parent")];
        }
        let mut remap = vec![0; removed.len()];
        let mut kept = Vec::with_capacity(removed.len());
        for (index, mut item) in self.nodes_mut().drain(..).enumerate() {
            if !removed[index] {
                remap[index] = kept.len();
                if let Some(parent) = parent_index(&item) {
                    item["parent"] = remap[parent].into();
                }
                kept.push(item);
            }
        }
        *self.nodes_mut() = kept;
        Ok(())
    }

    pub fn move_to(&mut self, node: usize, parent: usize, at: f64) -> Result<(), EditorProjectError> {
        self.node(node)?;
        self.sequence(parent)?;
        require_time(at)?;
        if node == 0 {
            return Err(invalid("the root clip cannot be moved"));
        }
        let mut ancestor = Some(parent);
        while let Some(index) = ancestor {
            if index == node {
                return Err(invalid("a clip cannot contain itself"));
            }
            ancestor = parent_index(&self.nodes()[index]);
        }
        self.nodes_mut()[node]["parent"] = parent.into();
        self.nodes_mut()[node]["at"] = at.into();
        if parent >= node {
            // Stable topological ordering repairs a move beneath a later group.
            // Every sibling retains its previous write order.
            let mut children = vec![Vec::new(); self.nodes().len()];
            for (index, item) in self.nodes().iter().enumerate().skip(1) {
                children[parent_index(item).expect("non-root parent")].push(index);
            }
            let mut order = Vec::with_capacity(children.len());
            let mut stack = vec![0];
            while let Some(index) = stack.pop() {
                order.push(index);
                stack.extend(children[index].iter().rev().copied());
            }
            let mut remap = vec![0; order.len()];
            for (new, &old) in order.iter().enumerate() {
                remap[old] = new;
            }
            let reordered = order
                .into_iter()
                .map(|old| {
                    let mut item = self.nodes()[old].clone();
                    if let Some(parent) = parent_index(&item) {
                        item["parent"] = remap[parent].into();
                    }
                    item
                })
                .collect();
            *self.nodes_mut() = reordered;
        }
        Ok(())
    }

    /// Field paths are private inspector keys, relative to a single node. Tree
    /// identity and placement changes use the structural commands above.
    pub fn set_field(&mut self, node: usize, path: &str, value: Value) -> Result<(), EditorProjectError> {
        self.node(node)?;
        if matches!(path, "/parent" | "/at" | "/kind") || !path.starts_with('/') {
            return Err(invalid("use a structural command to change clip placement or kind"));
        }
        let item = &mut self.nodes_mut()[node];
        match path {
            "/join_at" if item["kind"] == 3 => item["join_at"] = value,
            "/from" | "/effect" => {
                if item["kind"] != 0 {
                    return Err(invalid("only a value clip has a start value or effect"));
                }
                if value.is_null() {
                    item.as_object_mut().expect("node object").remove(&path[1..]);
                } else {
                    item[&path[1..]] = value;
                }
            }
            "/settings/curve" => {
                let settings = item
                    .get_mut("settings")
                    .and_then(Value::as_object_mut)
                    .ok_or_else(|| invalid("missing tween settings"))?;
                if value.is_null() {
                    settings.remove("curve");
                } else {
                    settings.insert("curve".to_owned(), value);
                }
            }
            _ => *item.pointer_mut(path).ok_or_else(|| invalid("unknown tween field"))? = value,
        }
        Ok(())
    }

    pub fn clip(&self) -> Result<TweenClip, EditorProjectError> {
        acacia_tween::engine::clip_deserialize(&serde_json::to_vec(&self.root).map_err(invalid)?).map_err(invalid)
    }
}

fn parent_index(node: &Value) -> Option<usize> {
    node["parent"]
        .as_i64()
        .filter(|&parent| parent >= 0)
        .map(|parent| parent as usize)
}

fn require_time(time: f64) -> Result<(), EditorProjectError> {
    if time.is_finite() && time >= 0. {
        Ok(())
    } else {
        Err(invalid("time must be finite and nonnegative"))
    }
}

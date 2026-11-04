use super::warp::TimeWarp;
use crate::{
    TweenError, TweenSettings,
    clip::{ClipContent, TweenClip},
};
use std::{ops::Deref, sync::Arc};

/// Child node indices. Leaves have none, so starting one allocates nothing here.
#[derive(Clone, Debug, Default)]
pub(crate) struct ChildIndices(Option<Arc<[usize]>>);

impl Deref for ChildIndices {
    type Target = [usize];

    #[inline]
    fn deref(&self) -> &[usize] {
        self.0.as_deref().unwrap_or(&[])
    }
}

#[derive(Debug)]
pub(crate) struct PreparedNode {
    pub content: ClipContent,
    pub settings: TweenSettings,
    pub parent: Option<usize>,
    pub at: f64,
    pub duration: f64,
    pub children: ChildIndices,
    pub subtree_end: usize,
    pub depth: u8,
    pub has_callbacks: bool,
    pub warp: Option<Arc<TimeWarp>>,
}

#[derive(Debug)]
pub(crate) struct PreparedClip {
    pub nodes: Vec<PreparedNode>,
    #[cfg(feature = "ffi")]
    pub target_names: hashbrown::HashSet<Arc<str>>,
    #[cfg(feature = "ffi")]
    pub callback_names: hashbrown::HashSet<Arc<str>>,
}

impl PreparedClip {
    pub(crate) fn compile(clip: &TweenClip) -> Result<Arc<Self>, TweenError> {
        measure_stage!(Preparation);
        let mut nodes = Vec::new();
        append(clip, None, 0., &mut nodes)?;
        #[cfg(feature = "ffi")]
        let (target_names, callback_names) = names(&nodes);
        Ok(Arc::new(Self {
            nodes,
            #[cfg(feature = "ffi")]
            target_names,
            #[cfg(feature = "ffi")]
            callback_names,
        }))
    }
}

/// Finishes a root whose children were placed directly after it, as `append`
/// does for a clip's. The root's duration is already the children's extent.
pub(crate) fn finish_root(nodes: &mut [PreparedNode]) -> Result<(), TweenError> {
    let count = nodes.len();
    let root = &mut nodes[0];
    root.settings.validate(root.duration)?;
    root.warp = TimeWarp::compile(&root.settings.ease)?.map(Arc::new);
    if root.warp.is_some() && !root.duration.is_finite() {
        return Err(TweenError::InvalidTime);
    }
    root.children = ChildIndices(Some((1..count).collect()));
    root.subtree_end = count;
    Ok(())
}

#[cfg(feature = "ffi")]
fn names(nodes: &[PreparedNode]) -> (hashbrown::HashSet<Arc<str>>, hashbrown::HashSet<Arc<str>>) {
    use crate::{clip::ClipCallback, target::TargetBinding};
    let mut targets = hashbrown::HashSet::new();
    let mut callbacks = hashbrown::HashSet::new();
    for node in nodes {
        match &node.content {
            ClipContent::To { target, .. } => {
                let mut source = target;
                while let TargetBinding::Channels { source: inner, .. } = source {
                    source = inner;
                }
                if let TargetBinding::Named(name) = source {
                    targets.insert(name.clone());
                }
            }
            ClipContent::Callback(ClipCallback::Named(name)) => {
                callbacks.insert(name.clone());
            }
            _ => {}
        }
    }
    (targets, callbacks)
}

fn append(
    clip: &TweenClip,
    parent: Option<usize>,
    at: f64,
    nodes: &mut Vec<PreparedNode>,
) -> Result<usize, TweenError> {
    let depth = parent.map_or(0, |parent| nodes[parent].depth + 1);
    if depth > 64 || nodes.len() >= 65_536 {
        return Err(TweenError::InvalidComposition);
    }
    let duration = clip.content_duration();
    let settings = clip.settings().clone();
    settings.validate(duration)?;
    let warp = if matches!(clip.node.content, ClipContent::Sequence { .. }) {
        TimeWarp::compile(&settings.ease)?.map(Arc::new)
    } else {
        None
    };
    if warp.is_some() && !duration.is_finite() {
        return Err(TweenError::InvalidTime);
    }
    let index = nodes.len();
    nodes.push(PreparedNode {
        content: clip.node.content.clone(),
        settings,
        parent,
        at,
        duration,
        depth,
        children: ChildIndices::default(),
        subtree_end: 0,
        has_callbacks: matches!(clip.node.content, ClipContent::Callback(_)),
        warp,
    });
    if let ClipContent::Sequence { children, .. } = &clip.node.content {
        let mut indices = Vec::with_capacity(children.len());
        for child in children.iter() {
            let child = append(&child.clip, Some(index), child.at, nodes)?;
            nodes[index].has_callbacks |= nodes[child].has_callbacks;
            indices.push(child);
        }
        nodes[index].children = ChildIndices(Some(indices.into()));
    }
    nodes[index].subtree_end = nodes.len();
    Ok(index)
}

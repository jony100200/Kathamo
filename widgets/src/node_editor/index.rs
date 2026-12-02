//! Persistent, derived node index. Public node vectors remain authoritative.
use super::types::{GraphNode, NodeConnection};
use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};
use ui_core::Rect;

#[derive(Debug, Default)]
pub struct NodeIndex {
    entries: Vec<(String, Option<Rect>)>,
    ids: HashMap<String, usize>,
    ordered: Vec<usize>,
    prefix_max: Vec<f32>,
    visible: Vec<usize>,
    rebuilds: u64,
    identity_rebuilds: u64,
    incremental_updates: u64,
    dirty: Vec<usize>,
    graph: ui_core::FlatAdjacency,
    graph_edges: Vec<(usize, usize)>,
    edge_scratch: Vec<(usize, usize)>,
    graph_identity: Option<u64>,
    graph_rebuilds: u64,
    degrees: Vec<usize>,
    visited: Vec<bool>,
    traversal: Vec<usize>,
}

impl NodeIndex {
    fn refresh(&mut self, nodes: &[GraphNode]) {
        let identity_changed = self.entries.len() != nodes.len()
            || self
                .entries
                .iter()
                .zip(nodes)
                .any(|((id, _), n)| id != &n.id);
        if !identity_changed {
            self.dirty.clear();
            for (i, (entry, node)) in self.entries.iter().zip(nodes).enumerate() {
                if entry.1 != node_bounds(node) {
                    self.dirty.push(i);
                }
            }
            if self.dirty.is_empty() {
                return;
            }
            // A small drag changes only a handful of intervals. Reuse the
            // existing sorted storage and recompute just the affected suffix.
            if self.dirty.len() <= 8 {
                let mut first = self.ordered.len();
                for &i in &self.dirty {
                    if let Some(old) = self.entries[i].1 {
                        if let Ok(at) = self.ordered.binary_search_by(|&j| {
                            self.entries[j]
                                .1
                                .unwrap()
                                .min
                                .x
                                .total_cmp(&old.min.x)
                                .then(j.cmp(&i))
                        }) {
                            self.ordered.remove(at);
                            first = first.min(at);
                        }
                    }
                    self.entries[i].1 = node_bounds(&nodes[i]);
                    if let Some(new) = self.entries[i].1 {
                        let at = self.ordered.partition_point(|&j| {
                            self.entries[j]
                                .1
                                .unwrap()
                                .min
                                .x
                                .total_cmp(&new.min.x)
                                .then(j.cmp(&i))
                                .is_lt()
                        });
                        self.ordered.insert(at, i);
                        first = first.min(at);
                    }
                }
                self.refresh_prefix(first);
                self.incremental_updates = self.incremental_updates.saturating_add(1);
                self.rebuilds = self.rebuilds.saturating_add(1);
                return;
            }
        }
        self.entries.truncate(nodes.len());
        for (i, n) in nodes.iter().enumerate() {
            let rect = node_bounds(n);
            if let Some((id, bounds)) = self.entries.get_mut(i) {
                if id != &n.id {
                    id.clone_from(&n.id);
                }
                *bounds = rect;
            } else {
                self.entries.push((n.id.clone(), rect));
            }
        }
        if identity_changed {
            self.ids.clear();
            for (i, (id, _)) in self.entries.iter().enumerate() {
                if !self.ids.contains_key(id.as_str()) {
                    self.ids.insert(id.clone(), i);
                }
            }
            self.identity_rebuilds = self.identity_rebuilds.saturating_add(1);
        }
        self.ordered.clear();
        self.ordered
            .extend((0..nodes.len()).filter(|&i| self.entries[i].1.is_some()));
        self.ordered.sort_unstable_by(|&a, &b| {
            self.entries[a]
                .1
                .unwrap()
                .min
                .x
                .total_cmp(&self.entries[b].1.unwrap().min.x)
                .then(a.cmp(&b))
        });
        self.refresh_prefix(0);
        self.rebuilds = self.rebuilds.saturating_add(1);
    }

    fn refresh_prefix(&mut self, first: usize) {
        self.prefix_max.truncate(first.min(self.ordered.len()));
        let mut max = self.prefix_max.last().copied().unwrap_or(f32::NEG_INFINITY);
        for &i in &self.ordered[self.prefix_max.len()..] {
            max = max.max(self.entries[i].1.unwrap().max.x);
            self.prefix_max.push(max);
        }
    }

    fn refresh_graph(&mut self, edges: &[NodeConnection]) {
        self.edge_scratch.clear();
        self.edge_scratch.extend(edges.iter().filter_map(|edge| {
            Some((
                *self.ids.get(edge.from_node.as_str())?,
                *self.ids.get(edge.to_node.as_str())?,
            ))
        }));
        if self.graph_identity != Some(self.identity_rebuilds)
            || self.edge_scratch != self.graph_edges
        {
            self.graph
                .rebuild(self.entries.len(), self.edge_scratch.iter().copied());
            std::mem::swap(&mut self.edge_scratch, &mut self.graph_edges);
            self.graph_identity = Some(self.identity_rebuilds);
            self.graph_rebuilds = self.graph_rebuilds.saturating_add(1);
        }
    }
    pub(crate) fn execution_order(&mut self, edges: &[NodeConnection]) -> &[usize] {
        self.refresh_graph(edges);
        self.degrees.clear();
        self.degrees.resize(self.entries.len(), 0);
        for i in 0..self.entries.len() {
            for &to in self.graph.neighbors(i) {
                self.degrees[to] += 1;
            }
        }
        self.traversal.clear();
        for (i, (id, _)) in self.entries.iter().enumerate() {
            if self.degrees[i] == 0 && self.ids.get(id.as_str()) == Some(&i) {
                self.traversal.push(i);
            }
        }
        let mut head = 0;
        while head < self.traversal.len() {
            let i = self.traversal[head];
            head += 1;
            for &to in self.graph.neighbors(i) {
                self.degrees[to] -= 1;
                if self.degrees[to] == 0 {
                    self.traversal.push(to);
                }
            }
        }
        &self.traversal
    }
    pub(crate) fn can_reach(
        &mut self,
        edges: &[NodeConnection],
        start: &str,
        target: &str,
    ) -> bool {
        if start == target {
            return true;
        }
        let (Some(&start), Some(&target)) = (self.ids.get(start), self.ids.get(target)) else {
            return false;
        };
        self.refresh_graph(edges);
        self.visited.clear();
        self.visited.resize(self.entries.len(), false);
        self.traversal.clear();
        self.traversal.push(start);
        self.visited[start] = true;
        let mut head = 0;
        while head < self.traversal.len() {
            let i = self.traversal[head];
            head += 1;
            for &to in self.graph.neighbors(i) {
                if to == target {
                    return true;
                }
                if !self.visited[to] {
                    self.visited[to] = true;
                    self.traversal.push(to);
                }
            }
        }
        false
    }

    pub fn incremental_updates(&self) -> u64 {
        self.incremental_updates
    }
    pub fn get(&self, id: &str) -> Option<usize> {
        self.ids.get(id).copied()
    }
    pub fn rebuilds(&self) -> u64 {
        self.rebuilds
    }
    pub fn query(&mut self, area: Rect) -> &[usize] {
        self.visible.clear();
        if !valid_rect(area) {
            return &self.visible;
        }
        let end = self
            .ordered
            .partition_point(|&i| self.entries[i].1.unwrap().min.x <= area.max.x);
        let start = self.prefix_max[..end].partition_point(|&x| x < area.min.x);
        self.visible.extend(
            self.ordered[start..end]
                .iter()
                .copied()
                .filter(|&i| self.entries[i].1.is_some_and(|rect| rect.intersects(area))),
        );
        self.visible.sort_unstable(); // preserve document z order
        &self.visible
    }
}

// Validate the original coordinates before Rect constructors normalize them.
fn node_bounds(node: &GraphNode) -> Option<Rect> {
    let bounds = Rect {
        min: node.pos,
        max: node.pos + node.size,
    };
    valid_rect(bounds).then_some(bounds)
}

fn valid_rect(r: Rect) -> bool {
    r.min.x.is_finite()
        && r.min.y.is_finite()
        && r.max.x.is_finite()
        && r.max.y.is_finite()
        && r.min.x <= r.max.x
        && r.min.y <= r.max.y
}

/// Cache is derived, so cloning an editor does not clone cached geometry, and
/// cache contents do not participate in document equality.
#[derive(Debug, Default)]
pub struct NodeIndexCache(Mutex<NodeIndex>);
impl Clone for NodeIndexCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}
impl PartialEq for NodeIndexCache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl NodeIndexCache {
    pub fn for_nodes(&self, nodes: &[GraphNode]) -> MutexGuard<'_, NodeIndex> {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.refresh(nodes);
        guard
    }
}

#[cfg(test)]
mod tests {
    use super::super::editor::NodeEditor;
    use super::*;
    use ui_core::Vec2;

    #[test]
    fn adjacency_reuses_topology_and_rebuilds_after_public_edge_changes() {
        let mut editor = NodeEditor::default();
        let a = editor.nodes[0].id.clone();
        let b = editor.nodes[1].id.clone();
        editor.connections.clear();
        editor.connections.push(NodeConnection {
            from_node: a.clone(),
            to_node: b.clone(),
            from_pin: "out".into(),
            to_pin: "in".into(),
        });
        assert!(editor.can_reach(&a, &b));
        assert!(!editor.can_reach(&b, &a));
        assert_eq!(editor.execution_order().len(), editor.nodes.len());
        assert_eq!(
            editor.index_cache.for_nodes(&editor.nodes).graph_rebuilds,
            1
        );
        editor.nodes[0].pos.x += 1.0;
        assert!(editor.can_reach(&a, &b));
        assert_eq!(
            editor.index_cache.for_nodes(&editor.nodes).graph_rebuilds,
            1
        );
        editor.connections[0].to_node = a.clone();
        assert!(!editor.can_reach(&a, &b));
        assert_eq!(editor.execution_order().len(), editor.nodes.len() - 1);
        assert_eq!(
            editor.index_cache.for_nodes(&editor.nodes).graph_rebuilds,
            2
        );
    }

    #[test]
    fn invalid_geometry_does_not_poison_visible_queries() {
        let mut editor = NodeEditor::default();
        editor.nodes.truncate(1);
        let mut bad = editor.nodes[0].clone();
        bad.id = "bad".into();
        bad.pos.x = f32::NAN;
        editor.nodes.push(bad);
        let area = Rect::from_min_size(Vec2::new(-10000.0, -10000.0), Vec2::new(20000.0, 20000.0));
        let mut index = editor.index_cache.for_nodes(&editor.nodes);
        assert_eq!(index.query(area), &[0]);
        assert_eq!(index.get("bad"), Some(1));
        drop(index);
        let mut index = editor.index_cache.for_nodes(&editor.nodes);
        assert_eq!(index.rebuilds(), 1);
        assert!(index
            .query(Rect {
                min: Vec2::new(f32::NAN, 0.0),
                max: Vec2::new(1.0, 1.0)
            })
            .is_empty());
    }

    #[test]
    fn incremental_intervals_match_brute_force_after_moves_and_invalidations() {
        let mut editor = NodeEditor::default();
        let template = editor.nodes[0].clone();
        editor.nodes = (0..200)
            .map(|i| {
                let mut n = template.clone();
                n.id = format!("n{i}");
                n.pos = Vec2::new((i % 20) as f32 * 10.0, (i / 20) as f32 * 20.0);
                n.size = Vec2::new(30.0, 30.0);
                n
            })
            .collect();
        for step in 0..40 {
            let i = step * 3;
            editor.nodes[i].pos = if step % 3 == 0 {
                Vec2::new(f32::NAN, 0.0)
            } else {
                Vec2::new(5.0, 5.0)
            };
            let area = Rect::from_min_size(Vec2::new(10.0, 10.0), Vec2::new(60.0, 60.0));
            let expected = editor
                .nodes
                .iter()
                .enumerate()
                .filter_map(|(i, n)| node_bounds(n).filter(|r| r.intersects(area)).map(|_| i))
                .collect::<Vec<_>>();
            let mut index = editor.index_cache.for_nodes(&editor.nodes);
            assert_eq!(index.query(area), expected);
        }
        assert_eq!(
            editor
                .index_cache
                .for_nodes(&editor.nodes)
                .incremental_updates(),
            39
        );
    }

    #[test]
    fn stable_spatial_index_tracks_public_mutations_and_z_order() {
        let mut editor = NodeEditor::default();
        let template = editor.nodes[0].clone();
        editor.nodes = (0..10000)
            .map(|i| {
                let mut n = template.clone();
                n.id = format!("node_{i}");
                n.pos = Vec2::new(i as f32 * 200.0, 0.0);
                n.size = Vec2::new(100.0, 100.0);
                n
            })
            .collect();
        let area = Rect::from_min_size(Vec2::new(20000.0, 0.0), Vec2::new(500.0, 100.0));
        {
            let mut index = editor.index_cache.for_nodes(&editor.nodes);
            assert_eq!(index.query(area), &[100, 101, 102]);
            assert_eq!(index.rebuilds(), 1);
        }
        {
            let mut index = editor.index_cache.for_nodes(&editor.nodes);
            assert_eq!(index.get("node_100"), Some(100));
            assert_eq!(index.query(area), &[100, 101, 102]);
            assert_eq!(index.rebuilds(), 1);
        }
        editor.nodes[9999].pos = Vec2::new(20000.0, 0.0);
        assert_eq!(
            editor.hit_test_node(Vec2::new(20010.0, 20.0)).as_deref(),
            Some("node_9999")
        );
        let index = editor.index_cache.for_nodes(&editor.nodes);
        assert_eq!(index.rebuilds(), 2);
        assert_eq!(index.identity_rebuilds, 1);
        assert_eq!(index.incremental_updates(), 1);
    }
}

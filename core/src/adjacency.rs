//! Compact directed adjacency for read-mostly graphs and layout trees.
#[derive(Debug, Default, Clone)]
pub struct FlatAdjacency {
    offsets: Vec<usize>,
    targets: Vec<usize>,
    cursor: Vec<usize>,
}
impl FlatAdjacency {
    /// Replace the graph while retaining storage. Invalid endpoints are ignored.
    pub fn rebuild(&mut self, count: usize, edges: impl Iterator<Item = (usize, usize)> + Clone) {
        self.offsets.clear();
        self.offsets.resize(count + 1, 0);
        for (from, to) in edges.clone() {
            if from < count && to < count {
                self.offsets[from + 1] += 1;
            }
        }
        for i in 1..self.offsets.len() {
            self.offsets[i] += self.offsets[i - 1];
        }
        self.targets.resize(self.offsets[count], 0);
        self.cursor.clear();
        self.cursor.extend_from_slice(&self.offsets[..count]);
        for (from, to) in edges {
            if from < count && to < count {
                self.targets[self.cursor[from]] = to;
                self.cursor[from] += 1;
            }
        }
    }
    pub fn neighbors(&self, index: usize) -> &[usize] {
        if index >= self.offsets.len().saturating_sub(1) {
            return &[];
        }
        &self.targets[self.offsets[index]..self.offsets[index + 1]]
    }
    pub fn edge_count(&self) -> usize {
        self.targets.len()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flat_edges_preserve_order_duplicates_and_reuse() {
        let mut graph = FlatAdjacency::default();
        graph.rebuild(4, [(2, 1), (0, 2), (2, 3), (2, 1), (0, 9)].into_iter());
        assert_eq!(graph.neighbors(2), &[1, 3, 1]);
        assert_eq!(graph.neighbors(0), &[2]);
        assert_eq!(graph.edge_count(), 4);
        graph.rebuild(2, [(1, 0)].into_iter());
        assert_eq!(graph.neighbors(1), &[0]);
        assert!(graph.neighbors(2).is_empty());
    }
}

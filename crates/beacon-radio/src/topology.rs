//! A materialized topology of radio nodes, obstacles and link budgets.

use super::model::{compute_link, link_cost, LinkBudget, NodeRadio, RadioConfig, RadioConfigError};
use super::obstacle::{validate_obstacles, Obstacle, ObstacleError};
use beacon_core::NodeId;
use beacon_core::MAX_NODES;
use std::collections::{BTreeMap, BTreeSet};

/// Link graph with symmetric budgeted links, per-node enable state and manual
/// link cuts. The graph is rebuilt when geometry changes.
#[derive(Clone, Debug)]
pub struct LinkGraph {
    config: RadioConfig,
    nodes: BTreeMap<NodeId, NodeRadio>,
    obstacles: Vec<Obstacle>,
    links: BTreeMap<(NodeId, NodeId), LinkBudget>,
    cuts: BTreeSet<(NodeId, NodeId)>,
}

impl LinkGraph {
    /// Build a graph, validating configuration, node count, unique ids,
    /// positions and obstacles.
    pub fn new(
        config: RadioConfig,
        nodes: Vec<NodeRadio>,
        obstacles: Vec<Obstacle>,
    ) -> Result<Self, TopologyError> {
        config.validate().map_err(TopologyError::InvalidConfig)?;
        validate_obstacles(&obstacles).map_err(TopologyError::InvalidObstacle)?;
        if nodes.is_empty() {
            return Err(TopologyError::Empty);
        }
        if nodes.len() > MAX_NODES {
            return Err(TopologyError::TooManyNodes);
        }
        let mut map = BTreeMap::new();
        for node in nodes {
            node.validate().map_err(TopologyError::InvalidNode)?;
            if map.insert(node.id, node).is_some() {
                return Err(TopologyError::DuplicateNode(node.id));
            }
        }
        let mut graph = Self {
            config,
            nodes: map,
            obstacles,
            links: BTreeMap::new(),
            cuts: BTreeSet::new(),
        };
        graph.rebuild();
        Ok(graph)
    }

    /// Recompute every pair link. At most 2016 links for 64 nodes.
    pub fn rebuild(&mut self) {
        self.links.clear();
        let ids: Vec<NodeId> = self.nodes.keys().copied().collect();
        for (index, &a) in ids.iter().enumerate() {
            for &b in ids.iter().skip(index + 1) {
                if let (Some(node_a), Some(node_b)) = (self.nodes.get(&a), self.nodes.get(&b)) {
                    let budget = compute_link(&self.config, node_a, node_b, &self.obstacles);
                    self.links.insert((a, b), budget);
                }
            }
        }
    }

    /// Radio configuration.
    pub fn config(&self) -> &RadioConfig {
        &self.config
    }

    /// Obstacle list.
    pub fn obstacles(&self) -> &[Obstacle] {
        &self.obstacles
    }

    /// Replace obstacles and rebuild links.
    pub fn set_obstacles(&mut self, obstacles: Vec<Obstacle>) -> Result<(), TopologyError> {
        validate_obstacles(&obstacles).map_err(TopologyError::InvalidObstacle)?;
        self.obstacles = obstacles;
        self.rebuild();
        Ok(())
    }

    /// Number of nodes.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// All nodes in identifier order.
    pub fn nodes(&self) -> impl Iterator<Item = &NodeRadio> {
        self.nodes.values()
    }

    /// One node by id.
    pub fn node(&self, id: NodeId) -> Option<&NodeRadio> {
        self.nodes.get(&id)
    }

    /// All pair links in key order.
    pub fn links(&self) -> impl Iterator<Item = &LinkBudget> {
        self.links.values()
    }

    /// Number of pair links materialized.
    pub fn link_count(&self) -> usize {
        self.links.len()
    }

    /// Raw link budget, ignoring cuts and enable state.
    pub fn link_budget(&self, a: NodeId, b: NodeId) -> Option<&LinkBudget> {
        self.links.get(&Self::key(a, b))
    }

    /// Whether both nodes are enabled and no manual cut exists.
    pub fn path_enabled(&self, a: NodeId, b: NodeId) -> bool {
        if a == b {
            return false;
        }
        let both_enabled = self.nodes.get(&a).is_some_and(|n| n.enabled)
            && self.nodes.get(&b).is_some_and(|n| n.enabled);
        both_enabled && !self.cuts.contains(&Self::key(a, b))
    }

    /// Whether a link can carry frames absent interference.
    pub fn is_usable(&self, a: NodeId, b: NodeId) -> bool {
        if !self.path_enabled(a, b) {
            return false;
        }
        self.link_budget(a, b).is_some_and(|link| link.usable)
    }

    /// Static quality of a usable link, or zero when unusable.
    pub fn quality(&self, a: NodeId, b: NodeId) -> f64 {
        if !self.is_usable(a, b) {
            return 0.0;
        }
        self.link_budget(a, b).map_or(0.0, |link| link.quality)
    }

    /// Routing cost for a usable link, or `None`.
    pub fn link_cost(&self, a: NodeId, b: NodeId) -> Option<u32> {
        if !self.is_usable(a, b) {
            return None;
        }
        Some(
            self.link_budget(a, b)
                .map_or(2000, |link| link_cost(link.quality)),
        )
    }

    /// Sorted usable neighbours of a node.
    pub fn neighbors(&self, id: NodeId) -> Vec<NodeId> {
        let mut result = Vec::new();
        for (&(a, b), link) in &self.links {
            if a != id && b != id {
                continue;
            }
            let other = if a == id { b } else { a };
            if link.usable && self.path_enabled(id, other) {
                result.push(other);
            }
        }
        result.sort_unstable();
        result.dedup();
        result
    }

    /// Cut a link in both directions. Returns true when it was not already cut.
    pub fn cut(&mut self, a: NodeId, b: NodeId) -> bool {
        if a == b || !self.nodes.contains_key(&a) || !self.nodes.contains_key(&b) {
            return false;
        }
        self.cuts.insert(Self::key(a, b))
    }

    /// Restore a previously cut link. Returns true when a cut was removed.
    pub fn restore(&mut self, a: NodeId, b: NodeId) -> bool {
        self.cuts.remove(&Self::key(a, b))
    }

    /// Whether a manual cut exists between two nodes.
    pub fn is_cut(&self, a: NodeId, b: NodeId) -> bool {
        self.cuts.contains(&Self::key(a, b))
    }

    /// All manual cuts in normalized order.
    pub fn cuts(&self) -> impl Iterator<Item = (NodeId, NodeId)> + '_ {
        self.cuts.iter().copied()
    }

    /// Remove every manual cut.
    pub fn clear_cuts(&mut self) {
        self.cuts.clear();
    }

    /// Enable or disable a node and rebuild derived usability.
    pub fn set_enabled(&mut self, id: NodeId, enabled: bool) -> bool {
        match self.nodes.get_mut(&id) {
            Some(node) => {
                node.enabled = enabled;
                self.rebuild();
                true
            }
            None => false,
        }
    }

    /// Move a node and rebuild all links.
    pub fn move_node(&mut self, id: NodeId, x: f64, y: f64) -> bool {
        if !(x.is_finite() && y.is_finite()) {
            return false;
        }
        match self.nodes.get_mut(&id) {
            Some(node) => {
                node.pos = super::Vec2::new(x, y);
                self.rebuild();
                true
            }
            None => false,
        }
    }

    /// Number of usable links.
    pub fn usable_link_count(&self) -> usize {
        self.links
            .iter()
            .filter(|(&(a, b), link)| link.usable && self.path_enabled(a, b))
            .count()
    }

    /// Sum of usable qualities divided by the number of pair links, used as a
    /// coarse connectivity indicator in metrics.
    pub fn mean_usable_quality(&self) -> f64 {
        let mut sum = 0.0;
        let mut count = 0;
        for (&(a, b), link) in &self.links {
            if link.usable && self.path_enabled(a, b) {
                sum += link.quality;
                count += 1;
            }
        }
        if count == 0 {
            0.0
        } else {
            sum / count as f64
        }
    }

    /// Whether the enabled usable graph connects two nodes (BFS).
    pub fn connected(&self, from: NodeId, to: NodeId) -> bool {
        if from == to {
            return self.nodes.contains_key(&from);
        }
        if !self.nodes.contains_key(&from) || !self.nodes.contains_key(&to) {
            return false;
        }
        let mut seen = BTreeSet::new();
        let mut queue = std::collections::VecDeque::new();
        seen.insert(from);
        queue.push_back(from);
        while let Some(current) = queue.pop_front() {
            if current == to {
                return true;
            }
            for neighbor in self.neighbors(current) {
                if seen.insert(neighbor) {
                    queue.push_back(neighbor);
                }
            }
        }
        false
    }

    fn key(a: NodeId, b: NodeId) -> (NodeId, NodeId) {
        if a <= b {
            (a, b)
        } else {
            (b, a)
        }
    }
}

/// Topology construction error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopologyError {
    /// Radio configuration failed validation.
    InvalidConfig(RadioConfigError),
    /// A node failed validation.
    InvalidNode(RadioConfigError),
    /// Two nodes share an id.
    DuplicateNode(NodeId),
    /// No nodes were provided.
    Empty,
    /// More than [`MAX_NODES`] nodes were provided.
    TooManyNodes,
    /// An obstacle failed validation.
    InvalidObstacle(ObstacleError),
}

impl std::fmt::Display for TopologyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TopologyError::InvalidConfig(error) => write!(f, "invalid radio config: {error}"),
            TopologyError::InvalidNode(error) => write!(f, "invalid node: {error}"),
            TopologyError::DuplicateNode(id) => write!(f, "duplicate node id {id}"),
            TopologyError::Empty => f.write_str("topology has no nodes"),
            TopologyError::TooManyNodes => f.write_str("topology has too many nodes"),
            TopologyError::InvalidObstacle(error) => write!(f, "invalid obstacle: {error}"),
        }
    }
}

impl std::error::Error for TopologyError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::obstacle::ObstacleShape;
    use crate::Vec2;

    fn line(nodes: &[(NodeId, f64)]) -> LinkGraph {
        let radios = nodes
            .iter()
            .map(|&(id, x)| NodeRadio::new(id, Vec2::new(x, 0.0)))
            .collect();
        LinkGraph::new(RadioConfig::default(), radios, Vec::new()).unwrap()
    }

    #[test]
    fn builds_symmetric_links() {
        let graph = line(&[(1, 0.0), (2, 100.0), (3, 300.0)]);
        assert_eq!(graph.node_count(), 3);
        assert_eq!(graph.link_count(), 3);
        assert!(graph.is_usable(1, 2));
        assert!(graph.is_usable(2, 1));
        assert!(!graph.is_usable(1, 3));
        assert_eq!(graph.neighbors(2), vec![1, 3]);
        assert_eq!(graph.link_budget(1, 2), graph.link_budget(2, 1));
        assert!(graph.link_cost(1, 2).unwrap() >= 100);
        assert!(graph.mean_usable_quality() > 0.0);
        assert!(graph.connected(1, 2));
        assert!(graph.connected(1, 3));
    }

    #[test]
    fn cuts_are_symmetric_and_reversible() {
        let mut graph = line(&[(1, 0.0), (2, 100.0)]);
        assert!(graph.is_usable(1, 2));
        assert!(graph.cut(2, 1));
        assert!(!graph.cut(1, 2));
        assert!(graph.is_cut(1, 2));
        assert!(!graph.is_usable(1, 2));
        assert_eq!(graph.cuts().count(), 1);
        assert!(graph.restore(2, 1));
        assert!(!graph.restore(2, 1));
        assert!(graph.is_usable(1, 2));
        graph.cut(1, 2);
        graph.clear_cuts();
        assert!(!graph.is_cut(1, 2));
        assert!(!graph.cut(1, 1));
        assert!(!graph.cut(1, 99));
    }

    #[test]
    fn disabling_nodes_removes_usability() {
        let mut graph = line(&[(1, 0.0), (2, 150.0), (3, 300.0)]);
        assert!(graph.connected(1, 3));
        graph.set_enabled(2, false);
        assert!(!graph.is_usable(1, 2));
        assert!(!graph.neighbors(1).contains(&2));
        assert!(!graph.connected(1, 3));
        assert!(graph.set_enabled(2, true));
        assert!(graph.connected(1, 3));
        assert!(!graph.set_enabled(99, true));
    }

    #[test]
    fn moving_nodes_rebuilds_links() {
        let mut graph = line(&[(1, 0.0), (2, 100.0)]);
        assert!(graph.is_usable(1, 2));
        assert!(graph.move_node(2, 500.0, 0.0));
        assert!(!graph.is_usable(1, 2));
        assert!(graph.move_node(2, 50.0, 0.0));
        assert!(graph.is_usable(1, 2));
        assert!(!graph.move_node(2, f64::NAN, 0.0));
        assert!(!graph.move_node(99, 0.0, 0.0));
    }

    #[test]
    fn obstacles_are_validated_and_applied() {
        let radios = vec![
            NodeRadio::new(1, Vec2::new(0.0, 0.0)),
            NodeRadio::new(2, Vec2::new(150.0, 0.0)),
        ];
        let wall = Obstacle::new(
            1,
            ObstacleShape::Rect {
                x: 60.0,
                y: -10.0,
                w: 10.0,
                h: 20.0,
            },
            80.0,
        );
        let graph = LinkGraph::new(RadioConfig::default(), radios, vec![wall]).unwrap();
        assert!(!graph.is_usable(1, 2));
        assert_eq!(graph.obstacles().len(), 1);
        let mut graph = graph;
        assert!(graph.set_obstacles(Vec::new()).is_ok());
        assert!(graph.is_usable(1, 2));
        let bad = Obstacle::new(
            2,
            ObstacleShape::Circle {
                x: 0.0,
                y: 0.0,
                r: -1.0,
            },
            4.0,
        );
        assert!(graph.set_obstacles(vec![bad]).is_err());
    }

    #[test]
    fn duplicate_and_invalid_nodes_are_rejected() {
        let a = NodeRadio::new(1, Vec2::new(0.0, 0.0));
        let b = NodeRadio::new(1, Vec2::new(10.0, 0.0));
        assert_eq!(
            LinkGraph::new(RadioConfig::default(), vec![a, b], Vec::new()).unwrap_err(),
            TopologyError::DuplicateNode(1)
        );
        assert_eq!(
            LinkGraph::new(RadioConfig::default(), Vec::new(), Vec::new()).unwrap_err(),
            TopologyError::Empty
        );
        let many: Vec<_> = (0..(MAX_NODES as u32 + 1))
            .map(|id| NodeRadio::new(id, Vec2::new(0.0, 0.0)))
            .collect();
        assert_eq!(
            LinkGraph::new(RadioConfig::default(), many, Vec::new()).unwrap_err(),
            TopologyError::TooManyNodes
        );
        let mut bad = NodeRadio::new(1, Vec2::new(0.0, 0.0));
        bad.pos = Vec2::new(f64::INFINITY, 0.0);
        assert!(matches!(
            LinkGraph::new(RadioConfig::default(), vec![bad], Vec::new()).unwrap_err(),
            TopologyError::InvalidNode(_)
        ));
        assert!(TopologyError::Empty.to_string().contains("no nodes"));
    }

    #[test]
    fn complete_graph_has_expected_link_count() {
        let radios: Vec<_> = (0..16)
            .map(|id| {
                NodeRadio::new(
                    id,
                    Vec2::new((id as f64 % 4.0) * 30.0, (id as f64 / 4.0) * 30.0),
                )
            })
            .collect();
        let graph = LinkGraph::new(RadioConfig::default(), radios, Vec::new()).unwrap();
        assert_eq!(graph.link_count(), 16 * 15 / 2);
        assert_eq!(graph.node(0).unwrap().id, 0);
        assert!(graph.node(99).is_none());
    }
}

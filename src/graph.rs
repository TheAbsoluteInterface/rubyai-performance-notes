//! Graph view model and a deterministic force-directed simulation.
//! Rendering lives in the GUI; this module is pure engine so the CLI and
//! MCP server can expose the same graph.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

use egui::{Vec2, vec2};

use crate::settings::GraphSettings;
use crate::vault::{FileKind, LinkResolution, Vault};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphFilter {
    pub query: String,
    pub show_orphans: bool,
    pub show_attachments: bool,
    /// `(center, depth)` for the local graph.
    pub local: Option<(PathBuf, u32)>,
    pub show_tags: bool,
}

#[derive(Clone, Debug)]
pub struct GraphNode {
    pub rel: PathBuf,
    pub title: String,
    pub degree: usize,
    pub is_active: bool,
    pub kind: FileKind,
}

#[derive(Clone, Debug, Default)]
pub struct GraphData {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<(usize, usize)>,
    pub index: HashMap<PathBuf, usize>,
}

impl GraphData {
    pub fn signature(&self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for n in &self.nodes {
            n.rel.hash(&mut hasher);
        }
        for (a, b) in &self.edges {
            a.hash(&mut hasher);
            b.hash(&mut hasher);
        }
        hasher.finish()
    }
}

pub fn build_graph(vault: &Vault, filter: &GraphFilter, active: Option<&PathBuf>) -> GraphData {
    // 1. Adjacency over existing targets (notes + optionally assets).
    let mut neighbors: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    for (rel, note) in &vault.notes {
        for link in &note.links {
            let target = match vault.resolve_link(rel, &link.target) {
                LinkResolution::Note(t) => Some(t),
                LinkResolution::Asset(t) if filter.show_attachments => Some(t),
                _ => None,
            };
            if let Some(target) = target {
                if target != *rel {
                    neighbors.entry(rel.clone()).or_default().push(target.clone());
                    neighbors.entry(target).or_default().push(rel.clone());
                }
            }
        }
    }

    // 2. Candidate set.
    let mut candidates: HashSet<PathBuf> = HashSet::new();
    if let Some((center, depth)) = &filter.local {
        let mut visited: HashSet<PathBuf> = HashSet::new();
        let mut queue: VecDeque<(PathBuf, u32)> = VecDeque::new();
        visited.insert(center.clone());
        queue.push_back((center.clone(), 0));
        while let Some((cur, d)) = queue.pop_front() {
            if d >= *depth {
                continue;
            }
            for next in neighbors.get(&cur).into_iter().flatten() {
                if visited.insert(next.clone()) {
                    queue.push_back((next.clone(), d + 1));
                }
            }
        }
        candidates = visited;
    } else {
        for rel in vault.notes.keys() {
            candidates.insert(rel.clone());
        }
        if filter.show_attachments {
            for (rel, entry) in &vault.entries {
                if entry.kind != FileKind::Markdown && entry.kind != FileKind::Canvas {
                    if neighbors.contains_key(rel) {
                        candidates.insert(rel.clone());
                    }
                }
            }
        }
    }

    let query = filter.query.trim().to_lowercase();
    if !query.is_empty() {
        candidates.retain(|rel| {
            let title = rel
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            title.contains(&query) || crate::util::rel_key(rel).contains(&query)
        });
    }

    // 3. Keep candidates and edges between them; compute degrees.
    let mut node_set: HashSet<PathBuf> = candidates.clone();
    let mut degrees: HashMap<PathBuf, usize> = HashMap::new();
    for rel in &node_set {
        let deg = neighbors
            .get(rel)
            .map(|list| list.iter().filter(|t| node_set.contains(*t)).count())
            .unwrap_or(0);
        degrees.insert(rel.clone(), deg);
    }
    let is_local = filter.local.is_some();
    if !filter.show_orphans && !is_local && query.is_empty() {
        node_set.retain(|rel| degrees.get(rel).copied().unwrap_or(0) > 0);
    }
    if let Some((center, _)) = &filter.local {
        node_set.insert(center.clone());
    }

    // 4. Build ordered node list and edges.
    let mut rels: Vec<PathBuf> = node_set.into_iter().collect();
    rels.sort();
    let mut index: HashMap<PathBuf, usize> = HashMap::new();
    let mut nodes: Vec<GraphNode> = Vec::with_capacity(rels.len());
    for rel in rels {
        index.insert(rel.clone(), nodes.len());
        let entry_kind = vault
            .entries
            .get(&rel)
            .map(|e| e.kind)
            .unwrap_or(FileKind::Markdown);
        let title = vault
            .notes
            .get(&rel)
            .map(|n| n.stem.clone())
            .unwrap_or_else(|| {
                rel.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            });
        nodes.push(GraphNode {
            degree: degrees.get(&rel).copied().unwrap_or(0),
            is_active: active == Some(&rel),
            rel,
            title,
            kind: entry_kind,
        });
    }
    let mut edge_set: HashSet<(usize, usize)> = HashSet::new();
    let mut edges = Vec::new();
    for (rel, note) in &vault.notes {
        let Some(&a) = index.get(rel) else { continue };
        for link in &note.links {
            let target = match vault.resolve_link(rel, &link.target) {
                LinkResolution::Note(t) => Some(t),
                LinkResolution::Asset(t) if filter.show_attachments => Some(t),
                _ => None,
            };
            if let Some(target) = target {
                if let Some(&b) = index.get(&target) {
                    if a != b {
                        let key = if a < b { (a, b) } else { (b, a) };
                        // Preserve direction in `edges` via the ordered pair,
                        // but dedupe both directions as one relationship.
                        if edge_set.insert(key) {
                            edges.push((a, b));
                        }
                    }
                }
            }
        }
    }
    // Refresh degrees from the final edge list so they match what is drawn.
    let mut final_degree = vec![0usize; nodes.len()];
    for (a, b) in &edges {
        final_degree[*a] += 1;
        final_degree[*b] += 1;
    }
    for (i, n) in nodes.iter_mut().enumerate() {
        n.degree = final_degree[i];
    }
    GraphData {
        nodes,
        edges,
        index,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct GraphParams {
    pub link_force: f32,
    pub repel_force: f32,
    pub center_force: f32,
}

impl Default for GraphParams {
    fn default() -> Self {
        Self {
            link_force: 0.9,
            repel_force: 0.9,
            center_force: 0.35,
        }
    }
}

impl GraphParams {
    pub fn from_settings(s: &GraphSettings) -> Self {
        Self {
            link_force: s.link_force.clamp(0.05, 3.0),
            repel_force: s.repel_force.clamp(0.05, 3.0),
            center_force: s.center_force.clamp(0.0, 2.0),
        }
    }
}

pub struct GraphSim {
    pub data: GraphData,
    pub signature: u64,
    pub pos: HashMap<PathBuf, Vec2>,
    pub vel: HashMap<PathBuf, Vec2>,
    pub alpha: f32,
    pub params: GraphParams,
    pub pinned: HashSet<PathBuf>,
    pub steps: u64,
}

impl Default for GraphSim {
    fn default() -> Self {
        Self {
            data: GraphData::default(),
            signature: 0,
            pos: HashMap::new(),
            vel: HashMap::new(),
            alpha: 0.0,
            params: GraphParams::default(),
            pinned: HashSet::new(),
            steps: 0,
        }
    }
}

impl GraphSim {
    pub fn set_data(&mut self, data: GraphData, params: GraphParams) {
        let signature = data.signature();
        self.params = params;
        if signature != self.signature || self.data.nodes.len() != data.nodes.len() {
            // Seed positions: keep ones we already know, place the rest near
            // a placed neighbor or on a golden spiral.
            let golden = 2.399_963_2_f32;
            for (idx, node) in data.nodes.iter().enumerate() {
                if self.pos.contains_key(&node.rel) {
                    continue;
                }
                let mut seeded = None;
                // Try to sit next to an already placed linked node.
                for (a, b) in &data.edges {
                    let other = if *a == idx {
                        Some(*b)
                    } else if *b == idx {
                        Some(*a)
                    } else {
                        None
                    };
                    if let Some(o) = other {
                        if let Some(p) = self.pos.get(&data.nodes[o].rel) {
                            let angle = (idx as f32 * 1.618 + o as f32) * golden;
                            seeded = Some(*p + vec2(angle.cos(), angle.sin()) * 70.0);
                            break;
                        }
                    }
                }
                let p = seeded.unwrap_or_else(|| {
                    let angle = idx as f32 * golden;
                    let radius = 42.0 * ((idx + 1) as f32).sqrt();
                    vec2(angle.cos() * radius, angle.sin() * radius)
                });
                self.pos.insert(node.rel.clone(), p);
                self.vel.insert(node.rel.clone(), Vec2::ZERO);
            }
            let live: HashSet<PathBuf> = data.nodes.iter().map(|n| n.rel.clone()).collect();
            self.pos.retain(|k, _| live.contains(k));
            self.vel.retain(|k, _| live.contains(k));
            self.pinned.retain(|k| live.contains(k));
            self.data = data;
            self.signature = signature;
            self.alpha = 1.0;
            self.steps = 0;
            // Pre-settle so the graph looks good on the very first frame.
            self.warmup(150);
        } else {
            self.data = data;
        }
    }

    pub fn reheat(&mut self) {
        self.alpha = 1.0;
    }

    pub fn warmup(&mut self, steps: usize) {
        for _ in 0..steps {
            self.step_inner();
        }
    }

    /// One animation step. Returns true while the simulation is still warm.
    pub fn step(&mut self) -> bool {
        if self.data.nodes.is_empty() {
            return false;
        }
        if self.alpha <= 0.004 {
            return false;
        }
        self.step_inner();
        self.alpha > 0.004
    }

    fn step_inner(&mut self) {
        let n = self.data.nodes.len();
        if n == 0 {
            return;
        }
        let alpha = self.alpha.max(0.05);
        let params = self.params;
        let mut positions: Vec<Vec2> = Vec::with_capacity(n);
        for node in &self.data.nodes {
            positions.push(self.pos.get(&node.rel).copied().unwrap_or(Vec2::ZERO));
        }
        let mut forces = vec![Vec2::ZERO; n];

        // Repulsion via a spatial hash grid (keeps big vaults snappy).
        let cell_size = 170.0f32;
        let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, p) in positions.iter().enumerate() {
            let key = ((p.x / cell_size).floor() as i32, (p.y / cell_size).floor() as i32);
            grid.entry(key).or_default().push(i);
        }
        let repel = 5200.0 * params.repel_force;
        for i in 0..n {
            let pi = positions[i];
            let cx = (pi.x / cell_size).floor() as i32;
            let cy = (pi.y / cell_size).floor() as i32;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(bucket) = grid.get(&(cx + dx, cy + dy)) {
                        for &j in bucket {
                            if j <= i {
                                continue;
                            }
                            let mut delta = pi - positions[j];
                            let mut dist = delta.length();
                            if dist < 0.01 {
                                // Deterministic tiny nudge for coincident nodes.
                                let angle = (i * 37 + j * 71) as f32 * 0.5;
                                delta = vec2(angle.cos(), angle.sin()) * 0.5;
                                dist = 0.5;
                            }
                            let unit = delta / dist;
                            let magnitude = if dist < 36.0 {
                                (36.0 - dist) * 2.4 + repel / (36.0 * 36.0)
                            } else {
                                repel / (dist * dist)
                            };
                            let force = unit * magnitude.min(220.0);
                            forces[i] += force;
                            forces[j] -= force;
                        }
                    }
                }
            }
        }

        // Spring forces along links.
        let ideal = 96.0 + (n as f32).sqrt() * 2.0;
        for &(a, b) in &self.data.edges {
            let delta = positions[b] - positions[a];
            let dist = delta.length().max(0.01);
            let unit = delta / dist;
            let k = (dist - ideal) * 0.045 * params.link_force;
            let force = unit * k;
            forces[a] += force;
            forces[b] -= force;
        }

        // Gravity towards the centre.
        for (i, force) in forces.iter_mut().enumerate() {
            *force -= positions[i] * (0.012 * params.center_force);
        }

        // Integrate.
        for i in 0..n {
            let rel = &self.data.nodes[i].rel;
            if self.pinned.contains(rel) {
                continue;
            }
            let v = self.vel.entry(rel.clone()).or_insert(Vec2::ZERO);
            *v = (*v + forces[i] * alpha) * 0.74;
            let speed = v.length();
            if speed > 45.0 {
                *v *= 45.0 / speed;
            }
            let p = self.pos.entry(rel.clone()).or_insert(Vec2::ZERO);
            *p += *v;
            if p.x.abs() > 100_000.0 || p.y.abs() > 100_000.0 || p.x.is_nan() || p.y.is_nan() {
                *p = Vec2::ZERO;
                *v = Vec2::ZERO;
            }
        }
        self.alpha *= 0.985;
        self.steps += 1;
    }

    /// Bounding box of the current positions.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        let mut min = vec2(f32::INFINITY, f32::INFINITY);
        let mut max = vec2(f32::NEG_INFINITY, f32::NEG_INFINITY);
        for node in &self.data.nodes {
            if let Some(p) = self.pos.get(&node.rel) {
                min.x = min.x.min(p.x);
                min.y = min.y.min(p.y);
                max.x = max.x.max(p.x);
                max.y = max.y.max(p.y);
            }
        }
        if !min.x.is_finite() || !max.x.is_finite() {
            (Vec2::ZERO, Vec2::ZERO)
        } else {
            (min, max)
        }
    }

    pub fn node_at(&self, world: Vec2, radius: f32) -> Option<usize> {
        let mut best: Option<(f32, usize)> = None;
        for (i, node) in self.data.nodes.iter().enumerate() {
            if let Some(p) = self.pos.get(&node.rel) {
                let d = (*p - world).length();
                if d <= radius && best.map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, i));
                }
            }
        }
        best.map(|b| b.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::Vault;

    fn sample_vault() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        for (name, body) in [
            ("A.md", "[[B]] and [[C]]"),
            ("B.md", "[[C]]"),
            ("C.md", "no links"),
            ("Orphan.md", "alone"),
        ] {
            std::fs::write(dir.path().join(name), body).unwrap();
        }
        let vault = Vault::open(dir.path()).unwrap();
        (dir, vault)
    }

    #[test]
    fn builds_full_and_local_graphs() {
        let (_d, vault) = sample_vault();
        let filter = GraphFilter {
            show_orphans: true,
            ..Default::default()
        };
        let data = build_graph(&vault, &filter, None);
        assert_eq!(data.nodes.len(), 4);
        assert_eq!(data.edges.len(), 3);
        let filter = GraphFilter {
            show_orphans: false,
            ..Default::default()
        };
        let data = build_graph(&vault, &filter, None);
        assert_eq!(data.nodes.len(), 3);
        let filter = GraphFilter {
            local: Some((PathBuf::from("A.md"), 1)),
            show_orphans: true,
            ..Default::default()
        };
        let data = build_graph(&vault, &filter, None);
        let titles: HashSet<&str> = data.nodes.iter().map(|n| n.title.as_str()).collect();
        assert!(titles.contains("A") && titles.contains("B") && titles.contains("C"));
        assert!(!titles.contains("Orphan"));
    }

    #[test]
    fn simulation_settles_with_finite_positions() {
        let (_d, vault) = sample_vault();
        let filter = GraphFilter {
            show_orphans: true,
            ..Default::default()
        };
        let data = build_graph(&vault, &filter, None);
        let mut sim = GraphSim::default();
        sim.set_data(data, GraphParams::default());
        sim.warmup(400);
        for node in &sim.data.nodes {
            let p = sim.pos[&node.rel];
            assert!(p.x.is_finite() && p.y.is_finite());
            assert!(p.length() < 5000.0, "node {:?} drifted to {p:?}", node.rel);
        }
        // Linked nodes should end up reasonably close together.
        let a = sim.data.index[&PathBuf::from("A.md")];
        let b = sim.data.index[&PathBuf::from("B.md")];
        let d = (sim.pos[&sim.data.nodes[a].rel] - sim.pos[&sim.data.nodes[b].rel]).length();
        assert!(d < 400.0, "linked nodes too far apart: {d}");
        assert!(sim.node_at(sim.pos[&PathBuf::from("A.md")], 20.0).is_some());
    }
}

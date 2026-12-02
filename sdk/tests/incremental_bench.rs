//! Opt-in optimized benchmarks for layout invalidation and graph reachability.
use kathamo::prelude::*;
use std::{
    collections::{HashSet, VecDeque},
    time::Instant,
};

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(Vec2::new(x, y), Vec2::new(w, h))
}
fn median(mut durations: Vec<u128>) -> f64 {
    durations.sort_unstable();
    durations[durations.len() / 2] as f64 / 1000.0
}

#[test]
#[ignore = "explicit performance run"]
fn incremental_layout_and_graph() {
    let mut doc = DesignDocument::new("Layout benchmark", 800.0, 600.0);
    let parent = doc.add(DesignKind::Panel, "Active", rect(10.0, 10.0, 150.0, 100.0));
    let child = doc.add(DesignKind::Label, "Child", rect(5.0, 5.0, 70.0, 20.0));
    doc.find_mut(&child).unwrap().parent = Some(parent);
    let other = doc.add(
        DesignKind::Panel,
        "Outside",
        rect(2000.0, 2000.0, 150.0, 100.0),
    );
    for _ in 0..1000 {
        doc.add(DesignKind::Label, "Outside", rect(5.0, 5.0, 50.0, 20.0));
        doc.elements.last_mut().unwrap().parent = Some(other.clone());
    }
    let mut managed = VersionedDesignDocument::new(doc.clone());
    let mut regular = DesignRuntime::new();
    let mut tracked = DesignRuntime::new();
    let mut a = CommandBuffer::new();
    let mut b = CommandBuffer::new();
    let bounds = rect(0.0, 0.0, 800.0, 600.0);
    let pointer = PointerState::default();
    let palette = ThemePalette::dark();
    regular.render(&doc, &mut a, bounds, &pointer, &palette);
    tracked.render_versioned(&managed, &mut b, bounds, &pointer, &palette);
    let mut baseline = Vec::new();
    let mut optimized = Vec::new();
    for i in 0..210 {
        let r = rect(10.0 + ((i + 1) % 2) as f32, 10.0, 150.0, 100.0);
        doc.elements[0].bounds = r;
        managed.set_element_bounds(0, r);
        a.clear();
        b.clear();
        let t = Instant::now();
        regular.render(&doc, &mut a, bounds, &pointer, &palette);
        let ns = t.elapsed().as_nanos();
        if i >= 10 {
            baseline.push(ns);
        }
        let t = Instant::now();
        tracked.render_versioned(&managed, &mut b, bounds, &pointer, &palette);
        let ns = t.elapsed().as_nanos();
        if i >= 10 {
            optimized.push(ns);
        }
        assert_eq!(a.commands(), b.commands());
        assert_eq!(regular.last_layout_nodes(), tracked.last_layout_nodes());
    }
    println!(
        "LAYOUT elements={} regular_p50_us={:.3} tracked_p50_us={:.3} last_recomputed={}",
        doc.elements.len(),
        median(baseline),
        median(optimized),
        tracked.last_layout_nodes()
    );

    let mut graph = NodeEditor::default();
    let template = graph.nodes[0].clone();
    let count = 2000;
    graph.nodes = (0..count)
        .map(|i| {
            let mut node = template.clone();
            node.id = format!("n{i}");
            node.pos = Vec2::new(i as f32 * 10.0, 0.0);
            node
        })
        .collect();
    graph.connections = (0..count - 1)
        .map(|i| NodeConnection {
            from_node: format!("n{i}"),
            to_node: format!("n{}", i + 1),
            from_pin: "out".into(),
            to_pin: "in".into(),
        })
        .collect();
    let target = format!("n{}", count - 1);
    let old = || {
        let mut seen = HashSet::new();
        let mut queue = VecDeque::new();
        seen.insert("n0");
        queue.push_back("n0");
        while let Some(curr) = queue.pop_front() {
            for edge in &graph.connections {
                if edge.from_node == curr && seen.insert(edge.to_node.as_str()) {
                    if edge.to_node == target {
                        return true;
                    }
                    queue.push_back(edge.to_node.as_str());
                }
            }
        }
        false
    };
    assert!(graph.can_reach("n0", &target));
    let mut baseline = Vec::new();
    let mut optimized = Vec::new();
    for _ in 0..10 {
        let t = Instant::now();
        assert!(std::hint::black_box(old()));
        baseline.push(t.elapsed().as_nanos());
        let t = Instant::now();
        assert!(std::hint::black_box(graph.can_reach("n0", &target)));
        optimized.push(t.elapsed().as_nanos());
    }
    println!(
        "GRAPH nodes={count} edges={} repeated_scan_p50_us={:.3} flat_cached_p50_us={:.3}",
        graph.connections.len(),
        median(baseline),
        median(optimized)
    );
}

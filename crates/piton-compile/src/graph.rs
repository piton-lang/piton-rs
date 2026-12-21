//! Cycles in a directed graph of anchors.
//!
//! The resolver finds inheritance cycles, and the evaluator finds anchors that
//! copy themselves in. Both use the strongly connected components of a graph.
//! The walks have no recursion. Thus a long chain does not overflow the stack.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;

/// The nodes that are on a cycle. A node is on a cycle when it is in a
/// component with more than one node, or when it has an edge to itself.
///
/// The result maps each such node to the index of its component. Two nodes
/// with the same index are on the same cycles.
pub fn cyclic_components<N, F>(nodes: &[N], edges: F) -> HashMap<N, usize>
where
    N: Copy + Eq + Hash,
    F: Fn(N) -> Vec<N>,
{
    // This is the algorithm of Tarjan, with an explicit stack.
    let mut index: HashMap<N, usize> = HashMap::new();
    let mut low: HashMap<N, usize> = HashMap::new();
    let mut on_stack: HashSet<N> = HashSet::new();
    let mut stack: Vec<N> = Vec::new();
    let mut result: HashMap<N, usize> = HashMap::new();
    let mut component = 0usize;
    let mut counter = 0usize;

    for &root in nodes {
        if index.contains_key(&root) {
            continue;
        }
        // Each frame holds a node, its edges and the position of the next edge.
        let mut frames: Vec<(N, Vec<N>, usize)> = Vec::new();
        index.insert(root, counter);
        low.insert(root, counter);
        counter += 1;
        stack.push(root);
        on_stack.insert(root);
        frames.push((root, edges(root), 0));

        while let Some((node, targets, next)) = frames.last_mut() {
            let node = *node;
            if let Some(&target) = targets.get(*next) {
                *next += 1;
                if !index.contains_key(&target) {
                    index.insert(target, counter);
                    low.insert(target, counter);
                    counter += 1;
                    stack.push(target);
                    on_stack.insert(target);
                    frames.push((target, edges(target), 0));
                } else if on_stack.contains(&target) {
                    let lowest = low[&node].min(index[&target]);
                    low.insert(node, lowest);
                }
                continue;
            }
            let (_, targets, _) = frames.pop().expect("a frame");
            if let Some((parent, _, _)) = frames.last() {
                let lowest = low[parent].min(low[&node]);
                low.insert(*parent, lowest);
            }
            if low[&node] != index[&node] {
                continue;
            }
            let mut members = Vec::new();
            while let Some(member) = stack.pop() {
                on_stack.remove(&member);
                members.push(member);
                if member == node {
                    break;
                }
            }
            if members.len() > 1 || targets.contains(&node) {
                for member in members {
                    result.insert(member, component);
                }
                component += 1;
            }
        }
    }
    result
}

/// The shortest path of edges from `from` to `to`, without `from` and with
/// `to`. Only nodes that `keep` accepts can be on the path.
pub fn shortest_path<N, F, K>(from: N, to: N, edges: F, keep: K) -> Option<Vec<N>>
where
    N: Copy + Eq + Hash,
    F: Fn(N) -> Vec<N>,
    K: Fn(N) -> bool,
{
    let mut previous: HashMap<N, N> = HashMap::new();
    let mut queue: VecDeque<N> = VecDeque::from([from]);
    let mut seen: HashSet<N> = HashSet::from([from]);
    while let Some(node) = queue.pop_front() {
        for target in edges(node) {
            if target == to {
                let mut path = vec![to];
                let mut current = node;
                while current != from {
                    path.push(current);
                    current = previous[&current];
                }
                path.reverse();
                return Some(path);
            }
            if keep(target) && seen.insert(target) {
                previous.insert(target, node);
                queue.push_back(target);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_nodes_on_a_cycle_are_cyclic() {
        let graph: HashMap<u32, Vec<u32>> =
            HashMap::from([(0, vec![1]), (1, vec![2]), (2, vec![1]), (3, vec![3]), (4, vec![0])]);
        let edges = |node: u32| graph.get(&node).cloned().unwrap_or_default();
        let found = cyclic_components(&[0, 1, 2, 3, 4], edges);
        assert_eq!(found.len(), 3);
        assert_eq!(found[&1], found[&2]);
        assert_ne!(found[&1], found[&3]);
        assert_eq!(shortest_path(1, 1, edges, |_| true), Some(vec![2, 1]));
        assert_eq!(shortest_path(3, 3, edges, |_| true), Some(vec![3]));
    }

    #[test]
    fn a_long_chain_does_not_overflow_the_stack() {
        let count = 200_000u32;
        let edges = move |node: u32| if node + 1 < count { vec![node + 1] } else { vec![0] };
        let nodes: Vec<u32> = (0..count).collect();
        let found = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || cyclic_components(&nodes, edges).len())
            .expect("thread")
            .join()
            .expect("no overflow");
        assert_eq!(found, count as usize);
    }
}

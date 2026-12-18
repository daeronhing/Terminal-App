//! Split-pane layout: a binary tree per tab. Pure logic, no I/O.

use egui::{Rect, pos2};

pub type PaneId = u64;

/// How a split divides its area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Children side by side (left | right).
    Horizontal,
    /// Children stacked (top / bottom).
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    pub fn axis(self) -> Axis {
        match self {
            Dir::Left | Dir::Right => Axis::Horizontal,
            Dir::Up | Dir::Down => Axis::Vertical,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Leaf(PaneId),
    Split { axis: Axis, ratio: f32, a: Box<Node>, b: Box<Node> },
}

const MIN_RATIO: f32 = 0.1;
const MAX_RATIO: f32 = 0.9;

impl Node {
    pub fn contains(&self, id: PaneId) -> bool {
        match self {
            Node::Leaf(p) => *p == id,
            Node::Split { a, b, .. } => a.contains(id) || b.contains(id),
        }
    }

    pub fn first_leaf(&self) -> PaneId {
        match self {
            Node::Leaf(p) => *p,
            Node::Split { a, .. } => a.first_leaf(),
        }
    }

    pub fn leaves(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }

    fn collect(&self, out: &mut Vec<PaneId>) {
        match self {
            Node::Leaf(p) => out.push(*p),
            Node::Split { a, b, .. } => {
                a.collect(out);
                b.collect(out);
            }
        }
    }

    /// Replace leaf `target` with a split of `target` and `new_pane` (new one goes right/below).
    pub fn split(&mut self, target: PaneId, axis: Axis, new_pane: PaneId) -> bool {
        match self {
            Node::Leaf(p) if *p == target => {
                *self = Node::Split {
                    axis,
                    ratio: 0.5,
                    a: Box::new(Node::Leaf(target)),
                    b: Box::new(Node::Leaf(new_pane)),
                };
                true
            }
            Node::Leaf(_) => false,
            Node::Split { a, b, .. } => a.split(target, axis, new_pane) || b.split(target, axis, new_pane),
        }
    }

    /// Remove a leaf. The sibling takes over the parent's space.
    /// Returns `None` if the tree becomes empty.
    pub fn remove(self, target: PaneId) -> Option<Node> {
        match self {
            Node::Leaf(p) if p == target => None,
            leaf @ Node::Leaf(_) => Some(leaf),
            Node::Split { axis, ratio, a, b } => match (a.remove(target), b.remove(target)) {
                (Some(a), Some(b)) => Some(Node::Split { axis, ratio, a: Box::new(a), b: Box::new(b) }),
                (Some(x), None) | (None, Some(x)) => Some(x),
                (None, None) => None,
            },
        }
    }

    /// Lay out every leaf inside `area`, leaving `gap` points between siblings.
    pub fn rects(&self, area: Rect, gap: f32) -> Vec<(PaneId, Rect)> {
        let mut out = Vec::new();
        self.layout(area, gap, &mut out);
        out
    }

    fn layout(&self, area: Rect, gap: f32, out: &mut Vec<(PaneId, Rect)>) {
        match self {
            Node::Leaf(p) => out.push((*p, area)),
            Node::Split { axis, ratio, a, b } => {
                let (ra, rb) = split_rect(area, *axis, *ratio, gap);
                a.layout(ra, gap, out);
                b.layout(rb, gap, out);
            }
        }
    }

    /// Move the divider nearest to `id` along `dir`'s axis by `delta` (fraction of the split).
    pub fn resize(&mut self, id: PaneId, dir: Dir, delta: f32) -> bool {
        let signed = match dir {
            Dir::Right | Dir::Down => delta,
            Dir::Left | Dir::Up => -delta,
        };
        self.resize_inner(id, dir.axis(), signed)
    }

    fn resize_inner(&mut self, id: PaneId, want: Axis, delta: f32) -> bool {
        match self {
            Node::Leaf(_) => false,
            Node::Split { axis, ratio, a, b } => {
                let child = if a.contains(id) {
                    a
                } else if b.contains(id) {
                    b
                } else {
                    return false;
                };
                if child.resize_inner(id, want, delta) {
                    return true;
                }
                if *axis == want {
                    *ratio = (*ratio + delta).clamp(MIN_RATIO, MAX_RATIO);
                    return true;
                }
                false
            }
        }
    }
}

pub fn split_rect(area: Rect, axis: Axis, ratio: f32, gap: f32) -> (Rect, Rect) {
    match axis {
        Axis::Horizontal => {
            let x = area.min.x + area.width() * ratio;
            (
                Rect::from_min_max(area.min, pos2(x - gap / 2.0, area.max.y)),
                Rect::from_min_max(pos2(x + gap / 2.0, area.min.y), area.max),
            )
        }
        Axis::Vertical => {
            let y = area.min.y + area.height() * ratio;
            (
                Rect::from_min_max(area.min, pos2(area.max.x, y - gap / 2.0)),
                Rect::from_min_max(pos2(area.min.x, y + gap / 2.0), area.max),
            )
        }
    }
}

/// Find the pane adjacent to `from` in direction `dir`, given the laid-out rects.
pub fn neighbor(rects: &[(PaneId, Rect)], from: PaneId, dir: Dir) -> Option<PaneId> {
    let (_, f) = rects.iter().find(|(id, _)| *id == from)?;
    let eps = 1.0 + 8.0; // tolerate the gap between panes
    rects
        .iter()
        .filter(|(id, _)| *id != from)
        .filter_map(|(id, r)| {
            let (dist, overlap, off) = match dir {
                Dir::Right => (r.min.x - f.max.x, overlap(f.y_range(), r.y_range()), (r.center().y - f.center().y).abs()),
                Dir::Left => (f.min.x - r.max.x, overlap(f.y_range(), r.y_range()), (r.center().y - f.center().y).abs()),
                Dir::Down => (r.min.y - f.max.y, overlap(f.x_range(), r.x_range()), (r.center().x - f.center().x).abs()),
                Dir::Up => (f.min.y - r.max.y, overlap(f.x_range(), r.x_range()), (r.center().x - f.center().x).abs()),
            };
            (dist >= -1.0 && dist <= eps && overlap > 0.0).then_some((*id, dist, off))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)))
        .map(|(id, _, _)| id)
}

fn overlap(a: egui::Rangef, b: egui::Rangef) -> f32 {
    (a.max.min(b.max) - a.min.max(b.min)).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 100.0))
    }

    #[test]
    fn split_and_rects() {
        let mut n = Node::Leaf(1);
        assert!(n.split(1, Axis::Horizontal, 2));
        let r = n.rects(area(), 0.0);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0], (1, Rect::from_min_max(pos2(0.0, 0.0), pos2(50.0, 100.0))));
        assert_eq!(r[1], (2, Rect::from_min_max(pos2(50.0, 0.0), pos2(100.0, 100.0))));

        assert!(n.split(2, Axis::Vertical, 3));
        let r = n.rects(area(), 0.0);
        assert_eq!(r[2], (3, Rect::from_min_max(pos2(50.0, 50.0), pos2(100.0, 100.0))));
        assert_eq!(n.leaves(), vec![1, 2, 3]);
        assert!(!n.split(99, Axis::Vertical, 4));
    }

    #[test]
    fn remove_collapses_to_sibling() {
        let mut n = Node::Leaf(1);
        n.split(1, Axis::Horizontal, 2);
        n.split(2, Axis::Vertical, 3);
        let n = n.remove(2).unwrap();
        assert_eq!(n.leaves(), vec![1, 3]);
        let r = n.rects(area(), 0.0);
        assert_eq!(r[1].1, Rect::from_min_max(pos2(50.0, 0.0), pos2(100.0, 100.0)));
        let n = n.remove(1).unwrap();
        assert_eq!(n, Node::Leaf(3));
        assert!(n.remove(3).is_none());
    }

    #[test]
    fn neighbors() {
        // 1 | 2
        //   | 3
        let mut n = Node::Leaf(1);
        n.split(1, Axis::Horizontal, 2);
        n.split(2, Axis::Vertical, 3);
        let r = n.rects(area(), 4.0);
        assert_eq!(neighbor(&r, 1, Dir::Right), Some(2));
        assert_eq!(neighbor(&r, 2, Dir::Down), Some(3));
        assert_eq!(neighbor(&r, 3, Dir::Up), Some(2));
        assert_eq!(neighbor(&r, 3, Dir::Left), Some(1));
        assert_eq!(neighbor(&r, 1, Dir::Left), None);
        assert_eq!(neighbor(&r, 1, Dir::Up), None);
    }

    #[test]
    fn resize_moves_nearest_matching_divider() {
        let mut n = Node::Leaf(1);
        n.split(1, Axis::Horizontal, 2);
        n.split(2, Axis::Vertical, 3);
        assert!(n.resize(3, Dir::Left, 0.1)); // outer horizontal split
        assert!(n.resize(3, Dir::Up, 0.2)); // inner vertical split
        match &n {
            Node::Split { ratio, b, .. } => {
                assert!((ratio - 0.4).abs() < 1e-6);
                match b.as_ref() {
                    Node::Split { ratio, .. } => assert!((ratio - 0.3).abs() < 1e-6),
                    _ => panic!(),
                }
            }
            _ => panic!(),
        }
        for _ in 0..20 {
            n.resize(1, Dir::Left, 0.1);
        }
        match &n {
            Node::Split { ratio, .. } => assert!((ratio - MIN_RATIO).abs() < 1e-6),
            _ => panic!(),
        }
        let mut single = Node::Leaf(1);
        assert!(!single.resize(1, Dir::Left, 0.1));
    }
}

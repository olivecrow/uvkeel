//! Continuous triangle SAT and Euclidean gutter checks in pixel coordinates.
//! The BVH and optional oblique frame only rule out distant pairs.
use crate::{
    MAX_TRIANGLES, check_cancel,
    error::{Result, UvError},
    types::{ConflictPair, ValidationSummary},
};
use glam::DVec2;
use std::sync::atomic::AtomicBool;

#[derive(Clone, Copy, Debug)]
pub struct UvTriangle {
    pub points: [DVec2; 3],
    pub chart_id: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct ValidationOptions {
    pub width: f64,
    pub height: f64,
    pub padding: f64,
    /// Maximum exact comparisons. Leaf work has a separate limit.
    pub budget: usize,
    pub max_examples: usize,
    pub self_only: bool,
    pub check_bounds: bool,
}
impl Default for ValidationOptions {
    fn default() -> Self {
        Self {
            width: 2048.,
            height: 2048.,
            padding: 0.,
            budget: 8_000_000,
            max_examples: 32,
            self_only: false,
            check_bounds: true,
        }
    }
}

fn cross_error(edge: DVec2, delta: DVec2) -> f64 {
    8. * f64::EPSILON * ((edge.x * delta.y).abs() + (edge.y * delta.x).abs())
}
/// Reject ambiguous winding at any of the three possible local origins.
pub(crate) fn collapsed([a, b, c]: [DVec2; 3], twice_area: f64) -> bool {
    twice_area <= 2e-20
        || twice_area <= cross_error(b - a, c - a)
        || twice_area <= cross_error(c - b, a - b)
        || twice_area <= cross_error(a - c, b - c)
}
impl UvTriangle {
    fn edges(&self) -> impl Iterator<Item = (DVec2, DVec2)> {
        let [a, b, c] = self.points;
        [(a, b - a), (b, c - b), (c, a - c)].into_iter()
    }
    fn separates(&self, other: &Self) -> bool {
        let [a, b, c] = self.points;
        let winding = (b - a).perp_dot(c - a).signum();
        self.edges().any(|(origin, edge)| {
            other.points.iter().all(|&point| {
                let delta = point - origin;
                edge.perp_dot(delta) * winding <= cross_error(edge, delta)
            })
        })
    }
    fn below_margin(&self, other: &Self, squared: f64) -> bool {
        self.edges().any(|(origin, edge)| {
            let length_squared = edge.length_squared();
            other.points.iter().any(|&point| {
                let delta = point - origin;
                let fraction = (delta.dot(edge) / length_squared).clamp(0., 1.);
                (delta - edge * fraction).length_squared() < squared
            })
        })
    }
}

#[derive(Clone, Copy)]
struct Bounds {
    min: DVec2,
    max: DVec2,
}
impl Bounds {
    fn triangle([a, b, c]: [DVec2; 3]) -> Self {
        Self {
            min: a.min(b).min(c),
            max: a.max(b).max(c),
        }
    }
    fn union(self, other: Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }
    fn center2(self) -> DVec2 {
        self.min + self.max
    }
    fn near(self, other: Self, margin: f64) -> bool {
        let gap = DVec2::splat(margin);
        (self.max + gap).cmpge(other.min).all() && (other.max + gap).cmpge(self.min).all()
    }
}
#[derive(Clone, Copy)]
struct Node {
    bounds: Bounds,
    start: usize,
    end: usize,
    // Preorder layout. Left child immediately follows its parent.
    right: usize,
    uniform_chart: Option<i32>,
}
const LEAF_SIZE: usize = 8;
struct Tree<'a> {
    triangles: &'a [UvTriangle],
    boxes: Vec<Bounds>,
    order: Vec<usize>,
    nodes: Vec<Node>,
    dense: std::ops::Range<usize>,
    projected: Vec<Bounds>,
    guard: f64,
    token: &'a AtomicBool,
}
impl Tree<'_> {
    fn build(&mut self, start: usize, end: usize) -> Result<usize> {
        check_cancel(self.token)?;
        let indices = &mut self.order[start..end];
        let mut bounds = self.boxes[indices[0]];
        let mut low = bounds.center2();
        let mut high = low;
        for &i in &indices[1..] {
            let next = self.boxes[i];
            bounds = bounds.union(next);
            low = low.min(next.center2());
            high = high.max(next.center2());
        }
        let spread = high - low;
        // Long overlapping boxes with a small spread of centers identify
        // bundles of strips. Keep the largest such cluster for axis sampling.
        if indices.len() >= 64
            && indices.len() > self.dense.len()
            && (bounds.max - bounds.min).cmpgt(spread).all()
            && high != low
        {
            self.dense = start..end;
        }
        let index = self.nodes.len();
        self.nodes.push(Node {
            bounds,
            start,
            end,
            right: 0,
            uniform_chart: None,
        });
        let uniform = if indices.len() <= LEAF_SIZE {
            let id = self.triangles[indices[0]].chart_id;
            indices
                .iter()
                .all(|&i| self.triangles[i].chart_id == id)
                .then_some(id)
        } else {
            let axis = usize::from(spread.y > spread.x);
            let mid = indices.len() / 2;
            indices.select_nth_unstable_by(mid, |&a, &b| {
                let a = self.boxes[a].center2();
                let b = self.boxes[b].center2();
                a[axis]
                    .total_cmp(&b[axis])
                    .then_with(|| a[1 - axis].total_cmp(&b[1 - axis]))
            });
            let left = self.build(start, start + mid)?;
            let right = self.build(start + mid, end)?;
            self.nodes[index].right = right;
            self.nodes[left]
                .uniform_chart
                .filter(|&id| Some(id) == self.nodes[right].uniform_chart)
        };
        self.nodes[index].uniform_chart = uniform;
        Ok(index)
    }

    fn project_strips(&mut self) -> Result<()> {
        if self.dense.is_empty() {
            return Ok(());
        }
        let mut axis = DVec2::ZERO;
        let mut score = 0.;
        for sample in 0..32 {
            let i = self.order[self.dense.start + sample * self.dense.len() / 32];
            for (_, edge) in self.triangles[i].edges() {
                let oblique = edge.abs().min_element();
                if oblique > score {
                    axis = edge;
                    score = oblique
                }
            }
        }
        let root = self.nodes[0].bounds;
        let magnitude = root.min.abs().max(root.max.abs()).max_element();
        if score == 0. || magnitude >= f64::MAX / 4. {
            return Ok(());
        }
        axis /= axis.abs().max_element();
        let project = |p: DVec2| DVec2::new(axis.dot(p), axis.perp_dot(p));
        self.guard = 64. * f64::EPSILON * magnitude.max(1.);
        // Use one common frame across all splits. The rounding allowance
        // depends on the absolute coordinates, including translation.
        self.projected.resize(self.nodes.len(), root);
        for (i, node) in self.nodes.iter().enumerate().rev() {
            if i % 1024 == 0 {
                check_cancel(self.token)?
            }
            self.projected[i] = if node.right != 0 {
                self.projected[i + 1].union(self.projected[node.right])
            } else {
                self.order[node.start..node.end]
                    .iter()
                    .map(|&j| Bounds::triangle(self.triangles[j].points.map(project)))
                    .reduce(Bounds::union)
                    .unwrap()
            };
        }
        Ok(())
    }
    fn compare(&self, a: usize, b: usize, audit: &mut Audit) -> Result<()> {
        if audit.summary.incomplete {
            return Ok(());
        }
        let (left, right) = (self.nodes[a], self.nodes[b]);
        let options = audit.options;
        let uniform = left.uniform_chart.zip(right.uniform_chart);
        if options.self_only && uniform.is_some_and(|(x, y)| x != y) {
            return Ok(());
        }
        let margin = if options.self_only || uniform.is_some_and(|(x, y)| x == y) {
            0.
        } else {
            options.padding
        };
        if !left.bounds.near(right.bounds, margin) {
            return Ok(());
        }
        // Projected axis length is at most sqrt(2). A factor of two is conservative.
        if !self.projected.is_empty()
            && !self.projected[a].near(self.projected[b], 2. * margin + self.guard)
        {
            return Ok(());
        }
        if a == b && left.right != 0 {
            self.compare(a + 1, a + 1, audit)?;
            self.compare(left.right, left.right, audit)?;
            return self.compare(a + 1, left.right, audit);
        }
        if left.right != 0 && (right.right == 0 || left.end - left.start >= right.end - right.start)
        {
            self.compare(a + 1, b, audit)?;
            return self.compare(left.right, b, audit);
        }
        if right.right != 0 {
            self.compare(a, b + 1, audit)?;
            return self.compare(a, right.right, audit);
        }
        let result = &mut audit.summary;
        for row in left.start..left.end {
            let i = self.order[row];
            let start = if a == b { row + 1 } else { right.start };
            for &j in &self.order[start..right.end] {
                if result.broad_tests >= audit.broad_limit {
                    result.incomplete = true;
                    return Ok(());
                }
                result.broad_tests += 1;
                if result.broad_tests.is_multiple_of(8192) {
                    check_cancel(self.token)?
                }
                let first = &self.triangles[i];
                let second = &self.triangles[j];
                let separate = first.chart_id != second.chart_id;
                if separate && options.self_only {
                    continue;
                }
                let gap = if separate { options.padding } else { 0. };
                if !self.boxes[i].near(self.boxes[j], gap) {
                    continue;
                }
                if result.exact_tests >= options.budget {
                    result.incomplete = true;
                    return Ok(());
                }
                result.exact_tests += 1;
                let is_overlap = !first.separates(second) && !second.separates(first);
                if is_overlap {
                    result.overlaps += 1
                } else if gap > 0.
                    && (first.below_margin(second, gap * gap)
                        || second.below_margin(first, gap * gap))
                {
                    result.padding_violations += 1
                } else {
                    continue;
                }
                if let Some(flags) = &mut audit.flags {
                    flags[i] = 1;
                    flags[j] = 1
                }
                if result.examples.len() < options.max_examples {
                    result.examples.push(ConflictPair {
                        triangle_a: i.min(j),
                        triangle_b: i.max(j),
                        is_overlap,
                    })
                }
            }
        }
        Ok(())
    }
}
struct Audit<'a> {
    summary: ValidationSummary,
    options: ValidationOptions,
    broad_limit: usize,
    flags: Option<&'a mut [u8]>,
}

/// Inspect a triangle list in pixels. Optional flags are overwritten with
/// one byte per face. Geometric violations are reported in the summary.
pub fn validate(
    triangles: &[UvTriangle],
    options: &ValidationOptions,
    flags: Option<&mut [u8]>,
    token: &AtomicBool,
) -> Result<ValidationSummary> {
    validate_with_border(triangles, options, options.padding, flags, token)
}

/// Validate using an independent atlas-edge margin in pixels. The inter-chart
/// distance remains `options.padding`, including for faces in a rigid group.
pub fn validate_with_border(
    triangles: &[UvTriangle],
    options: &ValidationOptions,
    border: f64,
    mut flags: Option<&mut [u8]>,
    token: &AtomicBool,
) -> Result<ValidationSummary> {
    check_cancel(token)?;
    let n = triangles.len();
    let size = DVec2::new(options.width, options.height);
    let padding = options.padding;
    if !(1..=MAX_TRIANGLES).contains(&n)
        || !size.is_finite()
        || size.min_element() <= 0.
        || !padding.is_finite()
        || padding < 0.
        || !border.is_finite()
        || border < 0.
        || options.budget == 0
        || flags.as_ref().is_some_and(|v| v.len() != n)
    {
        return Err(UvError::InvalidInput);
    }
    // Delay storage for self-only scans. Other calls can populate the BVH
    // inputs directly while computing area and flags.
    let capacity = if options.self_only || n == 1 { 0 } else { n };
    let mut boxes = Vec::with_capacity(capacity);
    let mut order = Vec::with_capacity(capacity);
    let mut summary = ValidationSummary::default();
    let mut previous = None;
    let mut increasing = true;
    let mut repeated = false;
    for (i, triangle) in triangles.iter().enumerate() {
        if i % 8192 == 0 {
            check_cancel(token)?
        }
        let [a, b, c] = triangle.points;
        let bounds = Bounds::triangle(triangle.points);
        let twice = (b - a).perp_dot(c - a).abs();
        if !twice.is_finite() || !bounds.center2().is_finite() {
            return Err(UvError::InvalidInput);
        }
        let outside = options.check_bounds
            && (bounds.min.min_element() < border
                || bounds.max.cmpgt(size - DVec2::splat(border)).any());
        summary.outside += usize::from(outside);
        if capacity != 0 {
            boxes.push(bounds);
        }
        let flat = collapsed(triangle.points, twice);
        if let Some(buffer) = &mut flags {
            buffer[i] = u8::from(flat || outside)
        }
        if flat {
            summary.collapsed += 1;
            continue;
        }
        summary.total_area += twice * 0.5;
        if capacity != 0 {
            order.push(i);
        } else if !repeated && let Some(last) = previous.replace(triangle.chart_id) {
            increasing &= last < triangle.chart_id;
            repeated = last == triangle.chart_id;
        }
    }
    if !summary.total_area.is_finite() {
        return Err(UvError::InvalidInput);
    }
    let live = n - summary.collapsed;
    if live < 2 || (options.self_only && increasing) {
        return Ok(summary);
    }
    if options.self_only {
        let indices = (0..n).filter(|&i| {
            if summary.collapsed == 0 {
                return true;
            }
            let [a, b, c] = triangles[i].points;
            !collapsed([a, b, c], (b - a).perp_dot(c - a).abs())
        });
        // Unordered IDs with no adjacent duplicate need a membership check.
        if !repeated {
            let mut seen = std::collections::HashSet::with_capacity(live);
            if indices.clone().all(|i| seen.insert(triangles[i].chart_id)) {
                return Ok(summary);
            }
        }
        order.reserve(live);
        order.extend(indices);
        boxes.extend(triangles.iter().map(|t| Bounds::triangle(t.points)));
    }
    let mut tree = Tree {
        triangles,
        boxes,
        order,
        nodes: Vec::new(),
        dense: 0..0,
        projected: Vec::new(),
        guard: 0.,
        token,
    };
    tree.nodes
        .reserve(2 * tree.order.len().div_ceil(LEAF_SIZE).next_power_of_two() - 1);
    tree.build(0, tree.order.len())?;
    tree.project_strips()?;
    let mut audit = Audit {
        summary,
        options: *options,
        broad_limit: options.budget.max(64 * n),
        flags,
    };
    tree.compare(0, 0, &mut audit)?;
    check_cancel(token)?;
    Ok(audit.summary)
}

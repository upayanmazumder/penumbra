//! Deterministic k-means in OKLab.

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng, SeedableRng};

use crate::oklab::Lab;

/// One cluster: its center and how many points it holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Cluster {
    pub(crate) center: Lab,
    pub(crate) population: usize,
}

/// Groups `points` into at most `k` clusters.
///
/// The centers start from k-means++ with a ChaCha8 generator seeded with 0.
/// The loop stops after `max_iterations` or when no point changes cluster.
/// Clusters can be empty when the image has fewer distinct colors than `k`.
pub(crate) fn kmeans(points: &[Lab], k: usize, max_iterations: usize) -> Vec<Cluster> {
    if points.is_empty() || k == 0 {
        return Vec::new();
    }
    let mut centers = init_plus_plus(points, k);
    let mut assignment = vec![usize::MAX; points.len()];
    for _ in 0..max_iterations {
        let changed = assign(points, &centers, &mut assignment);
        update_centers(points, &assignment, &mut centers);
        if !changed {
            break;
        }
    }
    assign(points, &centers, &mut assignment);
    let mut population = vec![0; centers.len()];
    for &index in &assignment {
        population[index] += 1;
    }
    centers
        .into_iter()
        .zip(population)
        .map(|(center, population)| Cluster { center, population })
        .collect()
}

fn squared_distance(a: Lab, b: Lab) -> f32 {
    (a.l - b.l).powi(2) + (a.a - b.a).powi(2) + (a.b - b.b).powi(2)
}

fn nearest(point: Lab, centers: &[Lab]) -> (usize, f32) {
    let mut best = (0, f32::INFINITY);
    for (index, &center) in centers.iter().enumerate() {
        let distance = squared_distance(point, center);
        if distance < best.1 {
            best = (index, distance);
        }
    }
    best
}

/// Returns a float in `0.0..1.0` from the top 53 bits of the generator.
fn unit(rng: &mut ChaCha8Rng) -> f64 {
    (rng.next_u64() >> 11) as f64 / (1_u64 << 53) as f64
}

fn init_plus_plus(points: &[Lab], k: usize) -> Vec<Lab> {
    let mut rng = ChaCha8Rng::seed_from_u64(0);
    let first = ((unit(&mut rng) * points.len() as f64) as usize).min(points.len() - 1);
    let mut centers = vec![points[first]];
    let mut weights: Vec<f64> = points
        .iter()
        .map(|&p| f64::from(squared_distance(p, points[first])))
        .collect();
    while centers.len() < k {
        let total: f64 = weights.iter().sum();
        let next = if total > 0.0 {
            pick_weighted(&weights, unit(&mut rng) * total)
        } else {
            first
        };
        let center = points[next];
        centers.push(center);
        for (weight, &point) in weights.iter_mut().zip(points) {
            *weight = weight.min(f64::from(squared_distance(point, center)));
        }
    }
    centers
}

fn pick_weighted(weights: &[f64], target: f64) -> usize {
    let mut sum = 0.0;
    let mut last = 0;
    for (index, &weight) in weights.iter().enumerate() {
        if weight > 0.0 {
            sum += weight;
            last = index;
            if target < sum {
                return index;
            }
        }
    }
    last
}

fn assign(points: &[Lab], centers: &[Lab], assignment: &mut [usize]) -> bool {
    let mut changed = false;
    for (slot, &point) in assignment.iter_mut().zip(points) {
        let (index, _) = nearest(point, centers);
        if *slot != index {
            *slot = index;
            changed = true;
        }
    }
    changed
}

fn update_centers(points: &[Lab], assignment: &[usize], centers: &mut [Lab]) {
    let mut sums = vec![[0.0_f64; 4]; centers.len()];
    for (&index, point) in assignment.iter().zip(points) {
        let sum = &mut sums[index];
        sum[0] += f64::from(point.l);
        sum[1] += f64::from(point.a);
        sum[2] += f64::from(point.b);
        sum[3] += 1.0;
    }
    for (center, [l, a, b, count]) in centers.iter_mut().zip(sums) {
        if count > 0.0 {
            *center = Lab {
                l: (l / count) as f32,
                a: (a / count) as f32,
                b: (b / count) as f32,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lab(l: f32, a: f32, b: f32) -> Lab {
        Lab { l, a, b }
    }

    #[test]
    fn finds_two_groups() {
        let mut points = vec![lab(0.2, 0.1, 0.0); 30];
        points.extend(vec![lab(0.8, -0.1, 0.1); 10]);
        let clusters = kmeans(&points, 2, 12);
        let mut populations: Vec<_> = clusters.iter().map(|c| c.population).collect();
        populations.sort_unstable();
        assert_eq!(populations, vec![10, 30]);
    }

    #[test]
    fn single_color_fills_one_cluster() {
        let points = vec![lab(0.5, 0.0, 0.0); 16];
        let clusters = kmeans(&points, 5, 12);
        assert_eq!(clusters.len(), 5);
        assert_eq!(clusters.iter().map(|c| c.population).sum::<usize>(), 16);
        assert_eq!(clusters.iter().filter(|c| c.population > 0).count(), 1);
    }

    #[test]
    fn same_input_gives_same_clusters() {
        let points: Vec<_> = (0..200_u16)
            .map(|i| {
                let t = f32::from(i) / 200.0;
                lab(t, (t * 7.0).sin() * 0.2, (t * 3.0).cos() * 0.2)
            })
            .collect();
        assert_eq!(kmeans(&points, 5, 12), kmeans(&points, 5, 12));
    }

    #[test]
    fn empty_input_gives_no_clusters() {
        assert!(kmeans(&[], 5, 12).is_empty());
    }

    #[test]
    fn weighted_pick_skips_zero_weights() {
        assert_eq!(pick_weighted(&[0.0, 1.0, 0.0, 1.0], 0.5), 1);
        assert_eq!(pick_weighted(&[0.0, 1.0, 0.0, 1.0], 1.5), 3);
        assert_eq!(pick_weighted(&[0.0, 1.0, 0.0, 1.0], 9.0), 3);
    }
}

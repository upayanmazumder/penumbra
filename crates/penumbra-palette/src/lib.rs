//! Album art to the two glow colors.
//!
//! The extraction is deterministic. The same image always gives the same
//! palette, so the glow does not change between runs.

mod kmeans;
mod oklab;

use image::DynamicImage;
use image::imageops::FilterType;
use penumbra_core::{Palette, Rgb};

use crate::kmeans::{Cluster, kmeans};
use crate::oklab::{Lab, Lch};

/// The side of the square the image is resized to before clustering.
const SAMPLE_SIZE: u32 = 64;
/// The number of k-means clusters.
const CLUSTERS: usize = 5;
/// The most k-means iterations.
const MAX_ITERATIONS: usize = 12;
/// Clusters darker than this are dropped.
const MIN_LIGHTNESS: f32 = 0.15;
/// Clusters lighter than this are dropped.
const MAX_LIGHTNESS: f32 = 0.95;
/// Clusters with less chroma than this are dropped.
const MIN_CLUSTER_CHROMA: f32 = 0.03;
/// The smallest population share of the secondary cluster.
const MIN_SECONDARY_SHARE: f32 = 0.05;
/// The hue step from primary to secondary when no cluster qualifies.
const FALLBACK_HUE_STEP: f32 = 40.0;
/// The least chroma of an output color.
const MIN_OUTPUT_CHROMA: f32 = 0.08;
/// The lightness range of an output color.
const OUTPUT_LIGHTNESS: std::ops::RangeInclusive<f32> = 0.45..=0.85;

/// An error from palette extraction.
#[derive(Debug, thiserror::Error)]
pub enum PaletteError {
    /// The bytes are not a JPEG, PNG or WebP image the decoder can read.
    #[error("cannot decode the album art: {0}")]
    Decode(#[from] image::ImageError),
}

/// Decodes a JPEG, PNG or WebP image and extracts its palette.
///
/// # Errors
///
/// Returns [`PaletteError::Decode`] when the bytes cannot be decoded.
pub fn extract(image_bytes: &[u8]) -> Result<Palette, PaletteError> {
    let img = image::load_from_memory(image_bytes)?;
    Ok(extract_image(&img))
}

/// Extracts the primary and secondary glow colors of an image.
pub fn extract_image(img: &DynamicImage) -> Palette {
    let points: Vec<Lab> = img
        .resize_exact(SAMPLE_SIZE, SAMPLE_SIZE, FilterType::Triangle)
        .to_rgb8()
        .pixels()
        .map(|pixel| {
            let [r, g, b] = pixel.0;
            Lab::from_rgb(Rgb::new(r, g, b))
        })
        .collect();
    let clusters = kmeans(&points, CLUSTERS, MAX_ITERATIONS);
    let (primary, secondary) = choose(&clusters, points.len());
    Palette::new(to_output(primary), to_output(secondary))
}

/// Adjusts a color and converts it to 8-bit sRGB inside the lightness range.
///
/// Rounding to 8 bits can move the lightness a little past the range. Each
/// channel then steps by one until the color is back inside.
fn to_output(color: Lch) -> Rgb {
    let mut rgb = adjust(color).to_rgb_clipped();
    for _ in 0..8 {
        let l = Lab::from_rgb(rgb).l;
        let step = |channel: u8| {
            if l < *OUTPUT_LIGHTNESS.start() {
                channel.saturating_add(1)
            } else if l > *OUTPUT_LIGHTNESS.end() {
                channel.saturating_sub(1)
            } else {
                channel
            }
        };
        let next = Rgb::new(step(rgb.r), step(rgb.g), step(rgb.b));
        if next == rgb {
            break;
        }
        rgb = next;
    }
    rgb
}

/// A non-empty cluster with its population share.
#[derive(Debug, Clone, Copy)]
struct Candidate {
    center: Lab,
    share: f32,
}

impl Candidate {
    fn score(self) -> f32 {
        self.share * (self.center.chroma() + 0.05)
    }

    fn is_usable(self) -> bool {
        let l = self.center.l;
        (MIN_LIGHTNESS..=MAX_LIGHTNESS).contains(&l) && self.center.chroma() >= MIN_CLUSTER_CHROMA
    }
}

/// Picks the primary and secondary colors from the clusters.
fn choose(clusters: &[Cluster], total: usize) -> (Lch, Lch) {
    let all: Vec<Candidate> = clusters
        .iter()
        .filter(|cluster| cluster.population > 0)
        .map(|cluster| Candidate {
            center: cluster.center,
            share: cluster.population as f32 / total.max(1) as f32,
        })
        .collect();
    let usable: Vec<Candidate> = all.iter().copied().filter(|c| c.is_usable()).collect();
    let pool = if usable.is_empty() { all } else { usable };

    let Some((primary_index, primary)) = best_by(&pool, |c| c.score()) else {
        let black = Lch {
            l: 0.0,
            c: 0.0,
            h: 0.0,
        };
        return (black, rotate(black));
    };
    let others: Vec<Candidate> = pool
        .iter()
        .enumerate()
        .filter(|&(index, c)| index != primary_index && c.share >= MIN_SECONDARY_SHARE)
        .map(|(_, &c)| c)
        .collect();
    let primary_lch = primary.center.to_lch();
    let secondary = best_by(&others, |c| c.center.distance(primary.center))
        .map_or_else(|| rotate(primary_lch), |(_, c)| c.center.to_lch());
    (primary_lch, secondary)
}

/// Returns the first candidate with the highest key.
fn best_by(candidates: &[Candidate], key: impl Fn(Candidate) -> f32) -> Option<(usize, Candidate)> {
    let mut best: Option<(usize, Candidate, f32)> = None;
    for (index, &candidate) in candidates.iter().enumerate() {
        let value = key(candidate);
        if best.is_none_or(|(_, _, top)| value > top) {
            best = Some((index, candidate, value));
        }
    }
    best.map(|(index, candidate, _)| (index, candidate))
}

fn rotate(color: Lch) -> Lch {
    Lch {
        h: color.h + FALLBACK_HUE_STEP.to_radians(),
        ..color
    }
}

/// Raises the chroma to the minimum and clamps the lightness to the output range.
fn adjust(color: Lch) -> Lch {
    Lch {
        l: color
            .l
            .clamp(*OUTPUT_LIGHTNESS.start(), *OUTPUT_LIGHTNESS.end()),
        c: color.c.max(MIN_OUTPUT_CHROMA),
        h: color.h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn cluster(l: f32, a: f32, b: f32, population: usize) -> Cluster {
        Cluster {
            center: Lab { l, a, b },
            population,
        }
    }

    #[test]
    fn primary_prefers_colorful_clusters() {
        let clusters = [cluster(0.5, 0.01, 0.0, 60), cluster(0.6, 0.2, 0.0, 40)];
        let (primary, _) = choose(&clusters, 100);
        assert!((primary.c - 0.2).abs() < 1e-4, "got {primary:?}");
    }

    #[rstest]
    #[case::too_dark(cluster(0.1, 0.2, 0.0, 80))]
    #[case::too_light(cluster(0.97, 0.2, 0.0, 80))]
    #[case::too_gray(cluster(0.5, 0.02, 0.0, 80))]
    fn dull_clusters_are_dropped(#[case] dull: Cluster) {
        let clusters = [dull, cluster(0.6, 0.0, 0.1, 20)];
        let (primary, _) = choose(&clusters, 100);
        assert!((primary.l - 0.6).abs() < 1e-4, "got {primary:?}");
    }

    #[test]
    fn all_dull_clusters_are_kept() {
        let clusters = [cluster(0.05, 0.0, 0.0, 70), cluster(0.98, 0.0, 0.0, 30)];
        let (primary, secondary) = choose(&clusters, 100);
        assert!((primary.l - 0.05).abs() < 1e-4, "got {primary:?}");
        assert!((secondary.l - 0.98).abs() < 1e-4, "got {secondary:?}");
    }

    #[test]
    fn secondary_is_the_farthest_large_cluster() {
        let clusters = [
            cluster(0.6, 0.2, 0.0, 70),
            cluster(0.6, 0.15, 0.05, 20),
            cluster(0.6, -0.1, -0.1, 7),
            cluster(0.6, -0.2, 0.0, 3),
        ];
        let (_, secondary) = choose(&clusters, 100);
        let lab = secondary.to_lab();
        assert!((lab.a + 0.1).abs() < 1e-4, "got {lab:?}");
        assert!((lab.b + 0.1).abs() < 1e-4, "got {lab:?}");
    }

    #[test]
    fn secondary_falls_back_to_rotated_hue() {
        let clusters = [cluster(0.6, 0.2, 0.0, 98), cluster(0.6, -0.2, 0.0, 2)];
        let (primary, secondary) = choose(&clusters, 100);
        assert!((secondary.h - primary.h - 40.0_f32.to_radians()).abs() < 1e-4);
        assert!((secondary.c - primary.c).abs() < 1e-4);
    }

    #[test]
    fn adjust_raises_chroma_and_clamps_lightness() {
        let dark = adjust(Lch {
            l: 0.1,
            c: 0.01,
            h: 1.0,
        });
        assert_eq!((dark.l, dark.c, dark.h), (0.45, 0.08, 1.0));
        let light = adjust(Lch {
            l: 0.99,
            c: 0.3,
            h: 1.0,
        });
        assert_eq!((light.l, light.c), (0.85, 0.3));
    }
}

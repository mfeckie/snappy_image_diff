use std::cmp::Reverse;
use std::ops::Range;

use image::RgbaImage;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub threshold: u8,
    pub dilation: u32,
    pub merge_distance: u32,
    pub min_changed_pixels: u64,
    pub max_regions: usize,
    pub max_coverage: f64,
}

/// Pixel bounds; `x1` and `y1` are exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

impl Rect {
    pub fn width(&self) -> u32 {
        self.x1 - self.x0
    }

    pub fn height(&self) -> u32 {
        self.y1 - self.y0
    }

    fn area(&self) -> u64 {
        u64::from(self.width()) * u64::from(self.height())
    }

    fn union(&self, other: &Rect) -> Rect {
        Rect {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    /// Whether the gap between the rects is at most `distance` on both axes.
    fn near(&self, other: &Rect, distance: u32) -> bool {
        let gap =
            |a0: u32, a1: u32, b0: u32, b1: u32| b0.saturating_sub(a1).max(a0.saturating_sub(b1));
        gap(self.x0, self.x1, other.x0, other.x1) <= distance
            && gap(self.y0, self.y1, other.y0, other.y1) <= distance
    }

    pub fn padded(&self, padding: u32, width: u32, height: u32) -> Rect {
        Rect {
            x0: self.x0.saturating_sub(padding),
            y0: self.y0.saturating_sub(padding),
            x1: self.x1.saturating_add(padding).min(width),
            y1: self.y1.saturating_add(padding).min(height),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub bounds: Rect,
    pub changed_pixels: u64,
}

impl Region {
    fn absorb(&mut self, other: Region) {
        self.bounds = self.bounds.union(&other.bounds);
        self.changed_pixels += other.changed_pixels;
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Detection {
    pub coverage: f64,
    pub regions: Vec<Region>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DimensionMismatch;

pub fn detect(
    baseline: &RgbaImage,
    current: &RgbaImage,
    options: &Options,
) -> Result<Detection, DimensionMismatch> {
    if baseline.dimensions() != current.dimensions() {
        return Err(DimensionMismatch);
    }
    if baseline.as_raw() == current.as_raw() {
        return Ok(Detection::default());
    }

    let (width, height) = baseline.dimensions();
    let (w, h) = (width as usize, height as usize);

    let mask = changed_mask(baseline, current, options.threshold);
    let joined = dilate(&mask, w, h, options.dilation as usize);
    let mut regions = merge(components(&mask, &joined, w), options.merge_distance);
    regions.retain(|region| region.changed_pixels >= options.min_changed_pixels);

    // Merged boxes are disjoint, so their areas sum to the covered area.
    let covered: u64 = regions.iter().map(|region| region.bounds.area()).sum();
    let coverage = covered as f64 / (f64::from(width) * f64::from(height));

    if coverage > options.max_coverage {
        regions.clear();
    }
    regions.sort_by_key(|region| {
        (
            Reverse(region.changed_pixels),
            region.bounds.y0,
            region.bounds.x0,
        )
    });
    regions.truncate(options.max_regions);

    Ok(Detection { coverage, regions })
}

/// Largest per-channel difference within `bounds`, so callers can tell a
/// change too faint to see from one the eye should catch.
pub fn max_delta(baseline: &RgbaImage, current: &RgbaImage, bounds: &Rect) -> u8 {
    let stride = baseline.width() as usize * 4;
    let (x0, x1) = (bounds.x0 as usize * 4, bounds.x1 as usize * 4);
    (bounds.y0 as usize..bounds.y1 as usize)
        .flat_map(|y| {
            let row = y * stride;
            baseline.as_raw()[row + x0..row + x1]
                .iter()
                .zip(&current.as_raw()[row + x0..row + x1])
        })
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0)
}

fn changed_mask(baseline: &RgbaImage, current: &RgbaImage, threshold: u8) -> Vec<bool> {
    let (baseline, _) = baseline.as_raw().as_chunks::<4>();
    let (current, _) = current.as_raw().as_chunks::<4>();
    baseline
        .iter()
        .zip(current)
        .map(|(a, b)| a.iter().zip(b).any(|(x, y)| x.abs_diff(*y) > threshold))
        .collect()
}

/// Square dilation of radius `r` as two separable sliding-window passes, so
/// cost does not grow with `r`.
fn dilate(mask: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    if r == 0 {
        return mask.to_vec();
    }

    let mut horizontal = vec![false; w * h];
    for (row, out) in mask.chunks_exact(w).zip(horizontal.chunks_exact_mut(w)) {
        let mut count: u32 = row[..r.min(w)].iter().map(|&set| u32::from(set)).sum();
        for (x, cell) in out.iter_mut().enumerate() {
            if let Some(&entering) = row.get(x + r) {
                count += u32::from(entering);
            }
            if let Some(leaving) = x.checked_sub(r + 1) {
                count -= u32::from(row[leaving]);
            }
            *cell = count > 0;
        }
    }

    let row = |y: usize| &horizontal[y * w..(y + 1) * w];
    let shift = |counts: &mut [u32], row: &[bool], entering: bool| {
        for (count, &set) in counts.iter_mut().zip(row) {
            if entering {
                *count += u32::from(set);
            } else {
                *count -= u32::from(set);
            }
        }
    };

    let mut out = vec![false; w * h];
    let mut counts = vec![0u32; w];
    for y in 0..r.min(h) {
        shift(&mut counts, row(y), true);
    }
    for (y, out_row) in out.chunks_exact_mut(w).enumerate() {
        if y + r < h {
            shift(&mut counts, row(y + r), true);
        }
        if let Some(leaving) = y.checked_sub(r + 1) {
            shift(&mut counts, row(leaving), false);
        }
        for (cell, &count) in out_row.iter_mut().zip(&counts) {
            *cell = count > 0;
        }
    }
    out
}

/// A horizontal run of `joined` pixels, with the changed pixels inside it.
struct Run {
    xs: Range<usize>,
    changed: Option<Region>,
}

/// 8-connected components of `joined`, labelled over runs rather than pixels.
/// Bounds and counts come from `mask` only, so dilation joins changes without
/// inflating their extent.
fn components(mask: &[bool], joined: &[bool], w: usize) -> Vec<Region> {
    let mut runs: Vec<Run> = Vec::new();
    let mut parent: Vec<usize> = Vec::new();
    let mut previous_row = 0..0;

    for (y, (row, changed_row)) in joined.chunks_exact(w).zip(mask.chunks_exact(w)).enumerate() {
        let row_start = runs.len();

        let mut x = 0;
        while let Some(offset) = row[x..].iter().position(|&set| set) {
            let x0 = x + offset;
            let x1 = row[x0..]
                .iter()
                .position(|&set| !set)
                .map_or(w, |len| x0 + len);
            parent.push(runs.len());
            runs.push(Run {
                xs: x0..x1,
                changed: changed_in(&changed_row[x0..x1], x0, y),
            });
            x = x1;
        }

        let mut above = previous_row.start;
        for current in row_start..runs.len() {
            let xs = runs[current].xs.clone();
            while above < previous_row.end && runs[above].xs.end < xs.start {
                above += 1;
            }
            let mut touching = above;
            while touching < previous_row.end && runs[touching].xs.start <= xs.end {
                union(&mut parent, touching, current);
                touching += 1;
            }
        }

        previous_row = row_start..runs.len();
    }

    let mut by_root: Vec<Option<Region>> = vec![None; runs.len()];
    for (index, run) in runs.iter().enumerate() {
        if let Some(region) = run.changed {
            match &mut by_root[find(&mut parent, index)] {
                Some(existing) => existing.absorb(region),
                slot => *slot = Some(region),
            }
        }
    }
    by_root.into_iter().flatten().collect()
}

fn changed_in(changed: &[bool], x0: usize, y: usize) -> Option<Region> {
    let first = changed.iter().position(|&set| set)?;
    let last = changed.iter().rposition(|&set| set)?;
    Some(Region {
        bounds: Rect {
            x0: (x0 + first) as u32,
            y0: y as u32,
            x1: (x0 + last + 1) as u32,
            y1: y as u32 + 1,
        },
        changed_pixels: changed.iter().filter(|&&set| set).count() as u64,
    })
}

fn find(parent: &mut [usize], mut index: usize) -> usize {
    while parent[index] != index {
        parent[index] = parent[parent[index]];
        index = parent[index];
    }
    index
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let (root_a, root_b) = (find(parent, a), find(parent, b));
    if root_a != root_b {
        parent[root_a.max(root_b)] = root_a.min(root_b);
    }
}

/// Absorbing a region can bring it within reach of ones already placed, so
/// passes repeat until nothing merges.
fn merge(mut regions: Vec<Region>, distance: u32) -> Vec<Region> {
    loop {
        let count = regions.len();
        let mut merged: Vec<Region> = Vec::with_capacity(count);
        for region in regions {
            match merged
                .iter_mut()
                .find(|existing| existing.bounds.near(&region.bounds, distance))
            {
                Some(existing) => existing.absorb(region),
                None => merged.push(region),
            }
        }
        if merged.len() == count {
            return merged;
        }
        regions = merged;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    const OPTIONS: Options = Options {
        threshold: 4,
        dilation: 2,
        merge_distance: 8,
        min_changed_pixels: 1,
        max_regions: 6,
        max_coverage: 0.5,
    };

    const BLACK: [u8; 4] = [0, 0, 0, 255];

    fn blank(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_pixel(width, height, Rgba([255, 255, 255, 255]))
    }

    fn rect(x0: u32, y0: u32, x1: u32, y1: u32) -> Rect {
        Rect { x0, y0, x1, y1 }
    }

    fn paint(image: &mut RgbaImage, area: Rect, colour: [u8; 4]) {
        for y in area.y0..area.y1 {
            for x in area.x0..area.x1 {
                image.put_pixel(x, y, Rgba(colour));
            }
        }
    }

    fn painted(width: u32, height: u32, areas: &[Rect]) -> (RgbaImage, RgbaImage) {
        let baseline = blank(width, height);
        let mut current = baseline.clone();
        for &area in areas {
            paint(&mut current, area, BLACK);
        }
        (baseline, current)
    }

    #[test]
    fn identical_images_have_no_regions() {
        let image = blank(50, 50);
        assert_eq!(detect(&image, &image, &OPTIONS), Ok(Detection::default()));
    }

    #[test]
    fn dimension_mismatch_is_an_error() {
        assert_eq!(
            detect(&blank(10, 10), &blank(10, 11), &OPTIONS),
            Err(DimensionMismatch)
        );
    }

    #[test]
    fn differences_at_or_below_threshold_are_ignored() {
        let baseline = blank(20, 20);
        let mut current = baseline.clone();
        paint(&mut current, rect(5, 5, 11, 11), [251, 251, 251, 255]);
        assert_eq!(
            detect(&baseline, &current, &OPTIONS),
            Ok(Detection::default())
        );
    }

    #[test]
    fn single_block_reports_exact_unpadded_bounds() {
        let (baseline, current) = painted(100, 100, &[rect(10, 20, 20, 25)]);
        let detection = detect(&baseline, &current, &OPTIONS).unwrap();
        assert_eq!(
            detection.regions,
            vec![Region {
                bounds: rect(10, 20, 20, 25),
                changed_pixels: 50
            }]
        );
        assert!((detection.coverage - 50.0 / 10_000.0).abs() < 1e-12);
    }

    #[test]
    fn one_pixel_outline_is_one_region() {
        let (baseline, current) = painted(
            100,
            100,
            &[
                rect(20, 20, 61, 21),
                rect(20, 50, 61, 51),
                rect(20, 20, 21, 51),
                rect(60, 20, 61, 51),
            ],
        );
        let detection = detect(&baseline, &current, &OPTIONS).unwrap();
        assert_eq!(detection.regions.len(), 1);
        assert_eq!(detection.regions[0].bounds, rect(20, 20, 61, 51));
    }

    #[test]
    fn nearby_fragments_merge_and_distant_ones_do_not() {
        let (baseline, current) = painted(
            200,
            200,
            &[
                rect(10, 10, 13, 13),
                rect(20, 10, 23, 13),
                rect(150, 150, 156, 156),
            ],
        );
        let detection = detect(&baseline, &current, &OPTIONS).unwrap();
        assert_eq!(
            detection.regions,
            vec![
                Region {
                    bounds: rect(150, 150, 156, 156),
                    changed_pixels: 36
                },
                Region {
                    bounds: rect(10, 10, 23, 13),
                    changed_pixels: 18
                },
            ]
        );
    }

    #[test]
    fn diagonal_neighbours_are_connected() {
        let baseline = blank(20, 20);
        let mut current = baseline.clone();
        for i in 0..10 {
            current.put_pixel(5 + i, 5 + i, Rgba(BLACK));
        }
        let options = Options {
            dilation: 0,
            merge_distance: 0,
            ..OPTIONS
        };
        let detection = detect(&baseline, &current, &options).unwrap();
        assert_eq!(detection.regions.len(), 1);
        assert_eq!(detection.regions[0].changed_pixels, 10);
    }

    #[test]
    fn u_shape_joined_from_below_is_one_component() {
        let (baseline, current) = painted(
            30,
            30,
            &[rect(5, 5, 6, 21), rect(15, 5, 16, 21), rect(5, 20, 16, 21)],
        );
        let options = Options {
            dilation: 0,
            merge_distance: 0,
            ..OPTIONS
        };
        let detection = detect(&baseline, &current, &options).unwrap();
        assert_eq!(detection.regions.len(), 1);
        assert_eq!(detection.regions[0].bounds, rect(5, 5, 16, 21));
    }

    #[test]
    fn small_regions_below_minimum_are_dropped() {
        let (baseline, current) = painted(100, 100, &[rect(5, 5, 6, 6), rect(50, 50, 60, 60)]);
        let options = Options {
            min_changed_pixels: 4,
            ..OPTIONS
        };
        let detection = detect(&baseline, &current, &options).unwrap();
        assert_eq!(detection.regions.len(), 1);
        assert_eq!(detection.regions[0].bounds, rect(50, 50, 60, 60));
    }

    #[test]
    fn coverage_above_maximum_returns_no_regions() {
        let (baseline, current) = painted(100, 100, &[rect(0, 30, 100, 100)]);
        let detection = detect(&baseline, &current, &OPTIONS).unwrap();
        assert!(detection.regions.is_empty());
        assert!((detection.coverage - 0.7).abs() < 1e-12);
    }

    #[test]
    fn keeps_only_the_largest_regions() {
        let areas: Vec<Rect> = (0..8u32)
            .map(|i| rect(i * 50, 5, i * 50 + i + 1, 6 + i))
            .collect();
        let (baseline, current) = painted(400, 40, &areas);
        let options = Options {
            max_regions: 3,
            ..OPTIONS
        };
        let detection = detect(&baseline, &current, &options).unwrap();
        let sizes: Vec<u64> = detection.regions.iter().map(|r| r.changed_pixels).collect();
        assert_eq!(sizes, vec![64, 49, 36]);
    }

    #[test]
    fn alpha_changes_count() {
        let baseline = blank(10, 10);
        let mut current = baseline.clone();
        current.put_pixel(3, 3, Rgba([255, 255, 255, 0]));
        let detection = detect(&baseline, &current, &OPTIONS).unwrap();
        assert_eq!(detection.regions.len(), 1);
    }

    #[test]
    fn padding_is_clamped_to_the_image() {
        assert_eq!(rect(2, 3, 9, 10).padded(5, 10, 12), rect(0, 0, 10, 12));
        assert_eq!(
            rect(20, 20, 31, 31).padded(5, 100, 100),
            rect(15, 15, 36, 36)
        );
    }

    #[test]
    fn rects_are_near_when_the_gap_is_within_distance() {
        let a = rect(0, 0, 10, 10);
        assert!(a.near(&rect(10, 0, 20, 10), 0));
        assert!(a.near(&rect(15, 0, 20, 10), 5));
        assert!(!a.near(&rect(16, 0, 20, 10), 5));
        assert!(!a.near(&rect(0, 16, 10, 20), 5));
    }

    #[test]
    fn max_delta_is_the_largest_channel_difference_inside_the_bounds() {
        let baseline = blank(20, 20);
        let mut current = baseline.clone();
        paint(&mut current, rect(2, 2, 4, 4), [250, 255, 255, 255]);
        paint(&mut current, rect(10, 10, 12, 12), [255, 155, 255, 255]);

        assert_eq!(max_delta(&baseline, &current, &rect(0, 0, 8, 8)), 5);
        assert_eq!(max_delta(&baseline, &current, &rect(0, 0, 20, 20)), 100);
        assert_eq!(max_delta(&baseline, &current, &rect(14, 14, 20, 20)), 0);
        assert_eq!(max_delta(&baseline, &current, &rect(5, 5, 5, 9)), 0);
    }

    #[test]
    fn dilation_extends_by_radius_only() {
        let mut mask = vec![false; 7 * 7];
        mask[3 * 7 + 3] = true;
        let dilated = dilate(&mask, 7, 7, 1);
        let set: Vec<(usize, usize)> = (0..49)
            .filter(|&i| dilated[i])
            .map(|i| (i % 7, i / 7))
            .collect();
        assert_eq!(
            set,
            vec![
                (2, 2),
                (3, 2),
                (4, 2),
                (2, 3),
                (3, 3),
                (4, 3),
                (2, 4),
                (3, 4),
                (4, 4)
            ]
        );
    }
}

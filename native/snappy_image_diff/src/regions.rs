use image::RgbaImage;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// A pixel counts as changed when any RGBA channel differs by more than this.
    pub threshold: u8,
    /// Radius in pixels used to join nearby changed pixels into one component.
    pub dilation: u32,
    /// Components whose bounding boxes are at most this many pixels apart are merged.
    pub merge_distance: u32,
    /// Merged regions with fewer changed pixels than this are discarded as noise.
    pub min_changed_pixels: u64,
    pub max_regions: usize,
    /// Above this fraction of the image covered by regions, no regions are returned.
    pub max_coverage: f64,
}

/// Inclusive pixel bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

impl Rect {
    pub fn width(&self) -> u32 {
        self.x1 - self.x0 + 1
    }

    pub fn height(&self) -> u32 {
        self.y1 - self.y0 + 1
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

    fn within(&self, other: &Rect, distance: u32) -> bool {
        let gap = |a0: u32, a1: u32, b0: u32, b1: u32| {
            if a1 < b0 {
                b0 - a1 - 1
            } else if b1 < a0 {
                a0 - b1 - 1
            } else {
                0
            }
        };
        gap(self.x0, self.x1, other.x0, other.x1) <= distance
            && gap(self.y0, self.y1, other.y0, other.y1) <= distance
    }

    pub fn padded(&self, padding: u32, width: u32, height: u32) -> Rect {
        Rect {
            x0: self.x0.saturating_sub(padding),
            y0: self.y0.saturating_sub(padding),
            x1: self.x1.saturating_add(padding).min(width - 1),
            y1: self.y1.saturating_add(padding).min(height - 1),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub bounds: Rect,
    pub changed_pixels: u64,
}

#[derive(Debug, PartialEq)]
pub struct Detection {
    /// Fraction of the image covered by all merged regions, before `max_regions` is applied.
    pub coverage: f64,
    /// Largest regions first; empty when `coverage` exceeds `max_coverage`.
    pub regions: Vec<Region>,
}

/// `None` when the images differ in size.
pub fn detect(baseline: &RgbaImage, current: &RgbaImage, options: &Options) -> Option<Detection> {
    if baseline.dimensions() != current.dimensions() {
        return None;
    }

    let empty = Detection {
        coverage: 0.0,
        regions: Vec::new(),
    };
    if baseline.as_raw() == current.as_raw() {
        return Some(empty);
    }

    let (width, height) = baseline.dimensions();
    let (w, h) = (width as usize, height as usize);

    let mask = changed_mask(baseline, current, options.threshold);
    let joined = dilate(&mask, w, h, options.dilation as usize);
    let mut regions = components(&mask, &joined, w, h);
    drop(joined);

    merge(&mut regions, options.merge_distance);
    regions.retain(|region| region.changed_pixels >= options.min_changed_pixels.max(1));

    if regions.is_empty() {
        return Some(empty);
    }

    // Boxes are disjoint after merging (overlapping boxes have a gap of zero),
    // so their areas sum to the area of the union.
    let covered: u64 = regions.iter().map(|region| region.bounds.area()).sum();
    let coverage = covered as f64 / (f64::from(width) * f64::from(height));

    if coverage > options.max_coverage {
        return Some(Detection {
            coverage,
            regions: Vec::new(),
        });
    }

    regions.sort_by(|a, b| {
        b.changed_pixels
            .cmp(&a.changed_pixels)
            .then(a.bounds.y0.cmp(&b.bounds.y0))
            .then(a.bounds.x0.cmp(&b.bounds.x0))
    });
    regions.truncate(options.max_regions);

    Some(Detection { coverage, regions })
}

fn changed_mask(baseline: &RgbaImage, current: &RgbaImage, threshold: u8) -> Vec<bool> {
    baseline
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(current.as_raw().as_chunks::<4>().0)
        .map(|(a, b)| a.iter().zip(b).any(|(x, y)| x.abs_diff(*y) > threshold))
        .collect()
}

/// Square dilation with radius `r`, done as two separable sliding-window
/// passes so memory stays at a couple of bytes per pixel regardless of `r`.
fn dilate(mask: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    if r == 0 {
        return mask.to_vec();
    }

    let mut horizontal = vec![false; w * h];
    for y in 0..h {
        let row = &mask[y * w..(y + 1) * w];
        let out = &mut horizontal[y * w..(y + 1) * w];
        let mut count = row[..r.min(w)].iter().filter(|&&set| set).count();
        for x in 0..w {
            if x + r < w && row[x + r] {
                count += 1;
            }
            if x > r && row[x - r - 1] {
                count -= 1;
            }
            out[x] = count > 0;
        }
    }

    let mut out = vec![false; w * h];
    let mut counts = vec![0u32; w];
    let add = |counts: &mut [u32], row: &[bool]| {
        for (count, &set) in counts.iter_mut().zip(row) {
            *count += u32::from(set);
        }
    };
    for y in 0..r.min(h) {
        add(&mut counts, &horizontal[y * w..(y + 1) * w]);
    }
    for y in 0..h {
        if y + r < h {
            add(&mut counts, &horizontal[(y + r) * w..(y + r + 1) * w]);
        }
        if y > r {
            let leaving = &horizontal[(y - r - 1) * w..(y - r) * w];
            for (count, &set) in counts.iter_mut().zip(leaving) {
                *count -= u32::from(set);
            }
        }
        for (cell, &count) in out[y * w..(y + 1) * w].iter_mut().zip(&counts) {
            *cell = count > 0;
        }
    }
    out
}

struct Run {
    x0: usize,
    x1: usize,
    y: usize,
    changed: u64,
    changed_x0: usize,
    changed_x1: usize,
}

/// 8-connected components of `joined`, labelled over horizontal runs rather
/// than per pixel. Each component's bounds and count come from the pixels in
/// `mask` only, so dilation joins changes without inflating their extent.
fn components(mask: &[bool], joined: &[bool], w: usize, h: usize) -> Vec<Region> {
    let mut runs: Vec<Run> = Vec::new();
    let mut parent: Vec<usize> = Vec::new();
    let mut previous_row = 0..0;

    for y in 0..h {
        let row_start = runs.len();
        let row = &joined[y * w..(y + 1) * w];
        let changed_row = &mask[y * w..(y + 1) * w];

        let mut x = 0;
        while x < w {
            if !row[x] {
                x += 1;
                continue;
            }
            let x0 = x;
            while x < w && row[x] {
                x += 1;
            }
            let x1 = x - 1;

            let mut run = Run {
                x0,
                x1,
                y,
                changed: 0,
                changed_x0: usize::MAX,
                changed_x1: 0,
            };
            for (offset, _) in changed_row[x0..=x1].iter().enumerate().filter(|(_, &set)| set) {
                run.changed += 1;
                run.changed_x0 = run.changed_x0.min(x0 + offset);
                run.changed_x1 = x0 + offset;
            }

            let index = runs.len();
            runs.push(run);
            parent.push(index);
        }

        let mut above = previous_row.start;
        for current in row_start..runs.len() {
            let (cx0, cx1) = (runs[current].x0, runs[current].x1);
            while above < previous_row.end && runs[above].x1 + 1 < cx0 {
                above += 1;
            }
            let mut touching = above;
            while touching < previous_row.end && runs[touching].x0 <= cx1 + 1 {
                union(&mut parent, touching, current);
                touching += 1;
            }
        }

        previous_row = row_start..runs.len();
    }

    let mut by_root: Vec<Option<Region>> = vec![None; runs.len()];
    for (index, run) in runs.iter().enumerate() {
        if run.changed == 0 {
            continue;
        }
        let bounds = Rect {
            x0: run.changed_x0 as u32,
            y0: run.y as u32,
            x1: run.changed_x1 as u32,
            y1: run.y as u32,
        };
        let root = find(&mut parent, index);
        by_root[root] = Some(match by_root[root] {
            Some(region) => Region {
                bounds: region.bounds.union(&bounds),
                changed_pixels: region.changed_pixels + run.changed,
            },
            None => Region {
                bounds,
                changed_pixels: run.changed,
            },
        });
    }

    by_root.into_iter().flatten().collect()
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

fn merge(regions: &mut Vec<Region>, distance: u32) {
    loop {
        let mut merged = false;
        let mut i = 0;
        while i < regions.len() {
            let mut j = i + 1;
            while j < regions.len() {
                if regions[i].bounds.within(&regions[j].bounds, distance) {
                    let other = regions.swap_remove(j);
                    regions[i] = Region {
                        bounds: regions[i].bounds.union(&other.bounds),
                        changed_pixels: regions[i].changed_pixels + other.changed_pixels,
                    };
                    merged = true;
                    j = i + 1;
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
        if !merged {
            return;
        }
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

    fn blank(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_pixel(width, height, Rgba([255, 255, 255, 255]))
    }

    fn paint(image: &mut RgbaImage, rect: Rect, colour: [u8; 4]) {
        for y in rect.y0..=rect.y1 {
            for x in rect.x0..=rect.x1 {
                image.put_pixel(x, y, Rgba(colour));
            }
        }
    }

    fn rect(x0: u32, y0: u32, x1: u32, y1: u32) -> Rect {
        Rect { x0, y0, x1, y1 }
    }

    #[test]
    fn identical_images_have_no_regions() {
        let image = blank(50, 50);
        let detection = detect(&image, &image, &OPTIONS).unwrap();
        assert_eq!(detection.coverage, 0.0);
        assert!(detection.regions.is_empty());
    }

    #[test]
    fn dimension_mismatch_is_none() {
        assert!(detect(&blank(10, 10), &blank(10, 11), &OPTIONS).is_none());
    }

    #[test]
    fn differences_at_or_below_threshold_are_ignored() {
        let baseline = blank(20, 20);
        let mut current = baseline.clone();
        paint(&mut current, rect(5, 5, 10, 10), [251, 251, 251, 255]);
        let detection = detect(&baseline, &current, &OPTIONS).unwrap();
        assert!(detection.regions.is_empty());
        assert_eq!(detection.coverage, 0.0);
    }

    #[test]
    fn single_block_reports_exact_unpadded_bounds() {
        let baseline = blank(100, 100);
        let mut current = baseline.clone();
        paint(&mut current, rect(10, 20, 19, 24), [0, 0, 0, 255]);

        let detection = detect(&baseline, &current, &OPTIONS).unwrap();
        assert_eq!(
            detection.regions,
            vec![Region {
                bounds: rect(10, 20, 19, 24),
                changed_pixels: 50
            }]
        );
        assert!((detection.coverage - 50.0 / 10_000.0).abs() < 1e-12);
    }

    #[test]
    fn one_pixel_outline_is_one_region() {
        let baseline = blank(100, 100);
        let mut current = baseline.clone();
        paint(&mut current, rect(20, 20, 60, 20), [200, 0, 0, 255]);
        paint(&mut current, rect(20, 50, 60, 50), [200, 0, 0, 255]);
        paint(&mut current, rect(20, 20, 20, 50), [200, 0, 0, 255]);
        paint(&mut current, rect(60, 20, 60, 50), [200, 0, 0, 255]);

        let detection = detect(&baseline, &current, &OPTIONS).unwrap();
        assert_eq!(detection.regions.len(), 1);
        assert_eq!(detection.regions[0].bounds, rect(20, 20, 60, 50));
    }

    #[test]
    fn nearby_fragments_merge_and_distant_ones_do_not() {
        let baseline = blank(200, 200);
        let mut current = baseline.clone();
        paint(&mut current, rect(10, 10, 12, 12), [0, 0, 0, 255]);
        paint(&mut current, rect(20, 10, 22, 12), [0, 0, 0, 255]);
        paint(&mut current, rect(150, 150, 155, 155), [0, 0, 0, 255]);

        let detection = detect(&baseline, &current, &OPTIONS).unwrap();
        assert_eq!(
            detection.regions,
            vec![
                Region {
                    bounds: rect(150, 150, 155, 155),
                    changed_pixels: 36
                },
                Region {
                    bounds: rect(10, 10, 22, 12),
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
            current.put_pixel(5 + i, 5 + i, Rgba([0, 0, 0, 255]));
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
        let baseline = blank(30, 30);
        let mut current = baseline.clone();
        paint(&mut current, rect(5, 5, 5, 20), [0, 0, 0, 255]);
        paint(&mut current, rect(15, 5, 15, 20), [0, 0, 0, 255]);
        paint(&mut current, rect(5, 20, 15, 20), [0, 0, 0, 255]);
        let options = Options {
            dilation: 0,
            merge_distance: 0,
            ..OPTIONS
        };
        let detection = detect(&baseline, &current, &options).unwrap();
        assert_eq!(detection.regions.len(), 1);
        assert_eq!(detection.regions[0].bounds, rect(5, 5, 15, 20));
    }

    #[test]
    fn small_regions_below_minimum_are_dropped() {
        let baseline = blank(100, 100);
        let mut current = baseline.clone();
        current.put_pixel(5, 5, Rgba([0, 0, 0, 255]));
        paint(&mut current, rect(50, 50, 59, 59), [0, 0, 0, 255]);
        let options = Options {
            min_changed_pixels: 4,
            ..OPTIONS
        };
        let detection = detect(&baseline, &current, &options).unwrap();
        assert_eq!(detection.regions.len(), 1);
        assert_eq!(detection.regions[0].bounds, rect(50, 50, 59, 59));
    }

    #[test]
    fn coverage_above_maximum_returns_no_regions() {
        let baseline = blank(100, 100);
        let mut current = baseline.clone();
        paint(&mut current, rect(0, 30, 99, 99), [0, 0, 0, 255]);
        let detection = detect(&baseline, &current, &OPTIONS).unwrap();
        assert!(detection.regions.is_empty());
        assert!((detection.coverage - 0.7).abs() < 1e-12);
    }

    #[test]
    fn keeps_only_the_largest_regions() {
        let baseline = blank(400, 40);
        let mut current = baseline.clone();
        for i in 0..8u32 {
            let x0 = i * 50;
            paint(&mut current, rect(x0, 5, x0 + i, 5 + i), [0, 0, 0, 255]);
        }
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
        assert_eq!(rect(2, 3, 8, 9).padded(5, 10, 12), rect(0, 0, 9, 11));
        assert_eq!(rect(20, 20, 30, 30).padded(5, 100, 100), rect(15, 15, 35, 35));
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
            vec![(2, 2), (3, 2), (4, 2), (2, 3), (3, 3), (4, 3), (2, 4), (3, 4), (4, 4)]
        );
    }
}

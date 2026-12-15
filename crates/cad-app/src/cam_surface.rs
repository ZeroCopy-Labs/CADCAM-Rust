//! Tool normals from the actual end contours, independent of the nominal circular fillet.
use crate::{
    cam::CamModel,
    cam_analysis::{ordered_unit_points, CamAnalysis, TubeSection, SURFACE_TOLERANCE},
    display::DisplayData,
};

struct Segment {
    a: [f64; 2],
    b: [f64; 2],
    angles: [f64; 2],
}

pub struct Surface {
    segments: Vec<Segment>,
    cells: Vec<Vec<usize>>,
    half: [f64; 2],
}

fn length(v: [f64; 2]) -> f64 {
    v[0].hypot(v[1])
}
fn difference(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn unit(v: [f64; 2]) -> [f64; 2] {
    let l = length(v);
    [v[0] / l, v[1] / l]
}
fn axis(v: [f64; 2]) -> bool {
    v[0].abs().min(v[1].abs()) <= length(v) * 1e-9
}
fn near(previous: f64, angle: f64) -> f64 {
    previous + (angle - previous + 180.0).rem_euclid(360.0) - 180.0
}

// An interrupted end can remain an ordinary unit. Require a single direction
// around the tube and contact with both adjacent faces, unlike a hole or slot.
fn crosses_corner(path: &[[f64; 3]], section: &TubeSection) -> bool {
    let mut on_y = false;
    let mut on_z = false;
    let mut previous = None;
    let mut direction = 0.0;
    for p in path {
        let (y, z) = (p[1] - section.center_y, p[2] - section.center_z);
        on_y |= (y.abs() - section.half_y()).abs() <= SURFACE_TOLERANCE;
        on_z |= (z.abs() - section.half_z()).abs() <= SURFACE_TOLERANCE;
        if let Some((py, pz)) = previous {
            let cross: f64 = py * z - pz * y;
            if cross.abs() > 1e-9 {
                if direction * cross < 0.0 {
                    return false;
                }
                direction = cross.signum();
            }
        }
        previous = Some((y, z));
    }
    on_y && on_z && direction != 0.0
}

impl Surface {
    pub fn new(analysis: &CamAnalysis, display: &DisplayData, cam: &CamModel) -> Self {
        let mut surface = Self {
            segments: Vec::new(),
            cells: vec![Vec::new(); 16 * 16],
            half: [1.0; 2],
        };
        let Some(section) = &analysis.tube_section else {
            return surface;
        };
        surface.half = [section.half_y(), section.half_z()];
        // Shared reference for holes and other paths which don't trace the tube perimeter.
        for face in &analysis.machining_sections {
            for id in &face.boundary_units {
                if !cam.unit(*id).is_some_and(|u| u.closed) {
                    continue;
                }
                let Some(path) = ordered_unit_points(display, cam, *id) else {
                    continue;
                };
                if [1, 2].iter().all(|i| {
                    let center = if *i == 1 {
                        section.center_y
                    } else {
                        section.center_z
                    };
                    path.iter().any(|p| p[*i] < center) && path.iter().any(|p| p[*i] > center)
                }) {
                    surface.add(&path, true, section);
                    surface.index();
                    return surface;
                }
            }
        }
        for face in &analysis.machining_sections {
            for id in &face.boundary_units {
                let Some(path) = ordered_unit_points(display, cam, *id) else {
                    continue;
                };
                surface.add(&path, cam.unit(*id).is_some_and(|u| u.closed), section);
            }
        }
        surface.index();
        surface
    }

    fn cell(&self, p: [f64; 2]) -> [usize; 2] {
        std::array::from_fn(|i| {
            (((p[i] + self.half[i]) / (2.0 * self.half[i]) * 16.0)
                .floor()
                .clamp(0.0, 15.0)) as usize
        })
    }

    fn index(&mut self) {
        for (i, segment) in self.segments.iter().enumerate() {
            let min = self.cell(std::array::from_fn(|j| {
                segment.a[j].min(segment.b[j]) - SURFACE_TOLERANCE
            }));
            let max = self.cell(std::array::from_fn(|j| {
                segment.a[j].max(segment.b[j]) + SURFACE_TOLERANCE
            }));
            for y in min[0]..=max[0] {
                for z in min[1]..=max[1] {
                    self.cells[y * 16 + z].push(i);
                }
            }
        }
    }

    // Consecutive samples can share YZ (axial motion, duplicate face seams).
    // Keep their source indices so collapsing the projection never drops a move.
    fn project(
        path: &[[f64; 3]],
        closed: bool,
        section: &TubeSection,
    ) -> (Vec<[f64; 2]>, Vec<usize>) {
        let mut points: Vec<[f64; 2]> = Vec::new();
        let mut indices = Vec::with_capacity(path.len());
        for p in path {
            let p = [p[1] - section.center_y, p[2] - section.center_z];
            if points
                .last()
                .is_none_or(|q| length(difference(p, *q)) > 1e-9)
            {
                points.push(p);
            }
            indices.push(points.len() - 1);
        }
        if closed
            && points.len() > 1
            && length(difference(points[0], *points.last().unwrap())) <= 1e-9
        {
            points.pop();
            for index in indices.iter_mut().rev().take_while(|i| **i == points.len()) {
                *index = 0;
            }
        }
        (points, indices)
    }

    fn add(&mut self, path: &[[f64; 3]], closed: bool, section: &TubeSection) {
        let (points, _) = Self::project(path, closed, section);
        if points.len() < 2 {
            return;
        }
        let n = points.len();
        let angles = Self::contour_angles(&points, closed, section);
        for i in 0..if closed { n } else { n - 1 } {
            let j = (i + 1) % n;
            let d = difference(points[j], points[i]);
            let angles = if axis(d) {
                let mut normal = [d[1], -d[0]];
                if normal[0] * (points[i][0] + points[j][0])
                    + normal[1] * (points[i][1] + points[j][1])
                    < 0.0
                {
                    normal = normal.map(|v| -v);
                }
                [normal[0].atan2(normal[1]).to_degrees(); 2]
            } else {
                [angles[i], angles[j]]
            };
            self.segments.push(Segment {
                a: points[i],
                b: points[j],
                angles,
            });
        }
    }

    /// A beam rotating about X has direction (0, sin A, cos A). Its dot
    /// product with the 3D cutting tangent vanishes for the YZ normal.
    fn contour_angles(points: &[[f64; 2]], closed: bool, section: &TubeSection) -> Vec<f64> {
        let n = points.len();
        (0..n)
            .map(|i| {
                let before =
                    (i > 0 || closed).then(|| difference(points[i], points[(i + n - 1) % n]));
                let after =
                    (i + 1 < n || closed).then(|| difference(points[(i + 1) % n], points[i]));
                let tangent = match (before, after) {
                    // A true straight face fixes the junction tangent exactly. Do not snap nearby curve samples.
                    (Some(a), Some(b)) if axis(a) && !axis(b) => a,
                    (Some(a), Some(b)) if axis(b) && !axis(a) => b,
                    // Equal parameter steps on circles and ellipses make the
                    // central difference parallel to the exact projected tangent.
                    (Some(a), Some(b)) => [a[0] + b[0], a[1] + b[1]],
                    (None, Some(a)) if n > 2 => {
                        let b = difference(points[2], points[1]);
                        let ratio = length(a) / (length(a) + length(b));
                        let (a, b) = (unit(a), unit(b));
                        [a[0] + (a[0] - b[0]) * ratio, a[1] + (a[1] - b[1]) * ratio]
                    }
                    (Some(a), None) if n > 2 => {
                        let b = difference(points[n - 2], points[n - 3]);
                        let ratio = length(a) / (length(a) + length(b));
                        let (a, b) = (unit(a), unit(b));
                        [a[0] + (a[0] - b[0]) * ratio, a[1] + (a[1] - b[1]) * ratio]
                    }
                    (Some(a), None) | (None, Some(a)) => a,
                    _ => {
                        return Self::nominal(
                            [
                                0.0,
                                points[i][0] + section.center_y,
                                points[i][1] + section.center_z,
                            ],
                            section,
                        )
                    }
                };
                let mut normal = [tangent[1], -tangent[0]];
                if normal[0] * points[i][0] + normal[1] * points[i][1] < 0.0 {
                    normal = normal.map(|v| -v);
                }
                if length(normal) < 1e-9 {
                    return Self::nominal(
                        [
                            0.0,
                            points[i][0] + section.center_y,
                            points[i][1] + section.center_z,
                        ],
                        section,
                    );
                }
                normal[0].atan2(normal[1]).to_degrees()
            })
            .collect()
    }

    /// Use this cut's own samples before consulting a different end at another X.
    /// Exclude overcut, fly connections and face holes from tangent estimation.
    pub fn path_angles(
        &self,
        path: &[[f64; 3]],
        closed: bool,
        end_cut: bool,
        section: &TubeSection,
    ) -> Vec<f64> {
        if path.len() >= 3 && (end_cut || crosses_corner(path, section)) {
            let (points, indices) = Self::project(path, closed, section);
            if points.len() >= 3 && points.windows(2).any(|p| !axis(difference(p[1], p[0]))) {
                let angles = Self::contour_angles(&points, closed, section);
                return indices.into_iter().map(|i| angles[i]).collect();
            }
        }
        path.iter().map(|&p| self.angle(p, section)).collect()
    }

    pub fn angle(&self, point: [f64; 3], section: &TubeSection) -> f64 {
        let p = [point[1] - section.center_y, point[2] - section.center_z];
        let fallback = Self::nominal(point, section);
        let mut best: Option<(f64, f64)> = None;
        let cell = self.cell(p);
        for index in &self.cells[cell[0] * 16 + cell[1]] {
            let segment = &self.segments[*index];
            let d = difference(segment.b, segment.a);
            let q = difference(p, segment.a);
            let t = ((q[0] * d[0] + q[1] * d[1]) / (d[0] * d[0] + d[1] * d[1])).clamp(0.0, 1.0);
            let distance = (q[0] - t * d[0]).hypot(q[1] - t * d[1]);
            let angle = segment.angles[0]
                + t * (near(segment.angles[0], segment.angles[1]) - segment.angles[0]);
            if best.is_none_or(|(old, a)| {
                distance < old - 1e-9
                    || (distance - old).abs() <= 1e-9
                        && (near(fallback, angle) - fallback).abs()
                            < (near(fallback, a) - fallback).abs()
            }) {
                best = Some((distance, angle));
            }
        }
        best.filter(|(distance, _)| *distance <= SURFACE_TOLERANCE)
            .map_or(fallback, |(_, angle)| angle)
    }

    /// Continuous rounded-rectangle fallback; no broad planar tolerance or negative corner radii.
    fn nominal(point: [f64; 3], section: &TubeSection) -> f64 {
        let y = point[1] - section.center_y;
        let z = point[2] - section.center_z;
        let r = section.corner_radius();
        let dy = (y.abs() - (section.half_y() - r)).max(0.0) * y.signum();
        let dz = (z.abs() - (section.half_z() - r)).max(0.0) * z.signum();
        if dy.hypot(dz) > 1e-9 {
            dy.atan2(dz).to_degrees()
        } else if section.half_y() - y.abs() < section.half_z() - z.abs() {
            90.0 * y.signum()
        } else if z < 0.0 {
            180.0
        } else {
            0.0
        }
    }
}

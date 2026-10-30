//! Three-stage, laser-off direct transfers for pure rectangular face zones.
use std::collections::{BTreeMap, BTreeSet};

use crate::{
    cam::{CamModel, UnitId},
    cam_analysis::{oriented_unit_path, CamAnalysis, PlanGroup, PlanUnit, TubeZone},
    cam_fly::{FlyPass, FlyStage, Operation},
    display::DisplayData,
};

type Point = [f64; 3];
const LENGTH_EPS: f64 = 1e-7;
const ANGLE_EPS: f64 = 1e-7;

pub struct Rectangle {
    pub unit: PlanUnit,
    edges: [Vec<Point>; 4],
    u: Point,
    v: Point,
    surface: f64,
}

/// Purity covers the whole finished group/zone, not just a convenient adjacent subset.
pub fn eligible(
    group: &PlanGroup,
    data: &DisplayData,
    cam: &CamModel,
) -> BTreeMap<UnitId, Rectangle> {
    let mut rectangles = BTreeMap::new();
    let mut mixed = BTreeSet::new();
    for unit in group.units.iter().filter(|u| !u.machining_cut) {
        if let Some(rectangle) = rectangle(unit, data, cam) {
            rectangles.insert(unit.unit_id, rectangle);
        } else {
            mixed.insert(unit.zone);
        }
    }
    rectangles.retain(|_, r| !mixed.contains(&r.unit.zone));
    rectangles
}

fn rectangle(unit: &PlanUnit, data: &DisplayData, cam: &CamModel) -> Option<Rectangle> {
    let owner = cam.unit(unit.unit_id)?;
    if !owner.closed
        || owner
            .members
            .iter()
            .any(|id| !data.entities.iter().any(|e| e.id == *id && e.line_only))
    {
        return None;
    }
    let (across, normal) = match unit.zone {
        TubeZone::TopFace | TubeZone::BottomFace => (1, 2),
        TubeZone::LeftFace | TubeZone::RightFace => (2, 1),
        _ => return None,
    };
    let raw = oriented_unit_path(data, cam, unit.unit_id, unit.direction)?;
    let mut points = Vec::new();
    for p in raw {
        if !p.iter().all(|v| v.is_finite()) {
            return None;
        }
        if points.last().is_none_or(|q| distance(*q, p) > LENGTH_EPS) {
            points.push(p);
        }
    }
    while points.len() > 1 && distance(points[0], *points.last()?) <= LENGTH_EPS {
        points.pop();
    }
    if points.len() < 4 {
        return None;
    }
    let surface = points[0][normal];
    if points.iter().any(|p| (p[normal] - surface).abs() > 1e-6) {
        return None;
    }
    let n = points.len();
    let mut corners = Vec::new();
    for i in 0..n {
        let a = subtract(points[i], points[(i + n - 1) % n]);
        let b = subtract(points[(i + 1) % n], points[i]);
        let cross = a[0] * b[across] - a[across] * b[0];
        if dot(a, b) <= 0.0 || cross.abs() > ANGLE_EPS * dot(a, a).sqrt() * dot(b, b).sqrt() {
            corners.push(i);
        }
    }
    if corners.len() != 4 {
        return None;
    }
    let edges: [Vec<Point>; 4] = std::array::from_fn(|i| {
        let mut edge = vec![points[corners[i]]];
        let mut j = corners[i];
        while j != corners[(i + 1) % 4] {
            j = (j + 1) % n;
            edge.push(points[j]);
        }
        edge
    });
    let mut directions = Vec::new();
    for edge in &edges {
        directions.push(normalize(subtract(*edge.last()?, edge[0]))?);
    }
    for i in 0..4 {
        if dot(directions[i], directions[(i + 1) % 4]).abs() > ANGLE_EPS
            || dot(directions[i], directions[(i + 2) % 4]) > -1.0 + ANGLE_EPS
        {
            return None;
        }
    }
    // Canonical U is closest to +X. At 45 degrees prefer its positive transverse component.
    let mut u = directions[0];
    for mut d in directions {
        if d[0] < -ANGLE_EPS || d[0].abs() <= ANGLE_EPS && d[across] < 0.0 {
            d = d.map(|x| -x);
        }
        if d[0] > u[0] + ANGLE_EPS || (d[0] - u[0]).abs() <= ANGLE_EPS && d[across] > u[across] {
            u = d;
        }
    }
    let mut v = [0.0; 3];
    v[0] = -u[across];
    v[across] = u[0];
    Some(Rectangle {
        unit: unit.clone(),
        edges,
        u,
        v,
        surface,
    })
}

pub fn operations(
    rectangles: &[&Rectangle],
    analysis: &CamAnalysis,
    default_z: f64,
    serial: &mut u32,
) -> Vec<Operation> {
    let mut batches: Vec<Vec<&Rectangle>> = Vec::new();
    for &rectangle in rectangles {
        let height = analysis.z_offset(rectangle.unit.unit_id, default_z);
        if let Some(batch) = batches.iter_mut().find(|b| {
            let first = b[0];
            (first.surface - rectangle.surface).abs() <= 1e-6
                && distance(first.u, rectangle.u) <= ANGLE_EPS
                && analysis.z_offset(first.unit.unit_id, default_z) == height
        }) {
            batch.push(rectangle);
        } else {
            batches.push(vec![rectangle]);
        }
    }
    let mut output = Vec::new();
    for batch in batches {
        let id = *serial;
        *serial += 1;
        emit(&batch, id, &mut output);
    }
    output
}

struct Edge<'a> {
    rectangle: &'a Rectangle,
    number: usize,
    path: Vec<Point>,
}

fn emit(batch: &[&Rectangle], id: u32, output: &mut Vec<Operation>) {
    let u = batch[0].u;
    let v = batch[0].v;
    let mut outbound = Vec::new();
    let mut returning = Vec::new();
    let mut snake = Vec::new();
    for &rectangle in batch {
        let mut parallel = Vec::new();
        for (number, path) in rectangle.edges.iter().enumerate() {
            let edge = Edge {
                rectangle,
                number,
                path: path.clone(),
            };
            let direction = normalize(subtract(*path.last().unwrap(), path[0])).unwrap();
            if dot(direction, u).abs() > 0.5 {
                parallel.push(edge);
            } else {
                snake.push(edge);
            }
        }
        parallel.sort_by(|a, b| projection(a, v).total_cmp(&projection(b, v)));
        // Recognition guarantees two edges in each family. Keep every source sample on its edge.
        outbound.push(parallel.remove(0));
        returning.push(parallel.remove(0));
    }
    let order = |a: &Edge, b: &Edge| {
        projection(a, u)
            .total_cmp(&projection(b, u))
            .then(projection(a, v).total_cmp(&projection(b, v)))
            .then(a.rectangle.unit.unit_id.cmp(&b.rectangle.unit.unit_id))
            .then(a.number.cmp(&b.number))
    };
    outbound.sort_by(order);
    returning.sort_by(|a, b| order(b, a));
    snake.sort_by(order);
    let mut previous = None;
    for mut edge in outbound {
        orient(&mut edge.path, u, true);
        append(output, edge, id, FlyStage::RectangleOut, &mut previous);
    }
    for mut edge in returning {
        orient(&mut edge.path, u, false);
        append(output, edge, id, FlyStage::RectangleReturn, &mut previous);
    }
    let mut positive = snake.first().is_none_or(|e| {
        let Some(p) = previous else {
            return true;
        };
        let forward = dot(subtract(*e.path.last().unwrap(), e.path[0]), v) > 0.0;
        let start_is_nearer = distance(p, e.path[0]) <= distance(p, *e.path.last().unwrap());
        forward == start_is_nearer
    });
    for mut edge in snake {
        orient(&mut edge.path, v, positive);
        append(output, edge, id, FlyStage::RectangleSnake, &mut previous);
        positive = !positive;
    }
}

fn append(
    output: &mut Vec<Operation>,
    edge: Edge,
    batch: u32,
    stage: FlyStage,
    previous: &mut Option<Point>,
) {
    let mut path = edge.path;
    let end = *path.last().unwrap();
    let gap_points = if let Some(p) = *previous {
        if p == path[0] {
            // Shared endpoint: suppress a transfer without manufacturing a zero-length G01.
            1
        } else {
            path.insert(0, p);
            2
        }
    } else {
        0
    };
    output.push(Operation {
        unit: edge.rectangle.unit.clone(),
        path: Some(path),
        gap_points,
        fly: Some(FlyPass {
            batch,
            stage,
            edge: Some((edge.number + 1) as u8),
        }),
    });
    *previous = Some(end);
}

fn projection(edge: &Edge, axis: Point) -> f64 {
    (dot(edge.path[0], axis) + dot(*edge.path.last().unwrap(), axis)) * 0.5
}

fn orient(path: &mut [Point], axis: Point, positive: bool) {
    if (dot(subtract(*path.last().unwrap(), path[0]), axis) > 0.0) != positive {
        path.reverse();
    }
}

fn normalize(p: Point) -> Option<Point> {
    let length = dot(p, p).sqrt();
    (length > LENGTH_EPS).then(|| p.map(|v| v / length))
}

fn subtract(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: Point, b: Point) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
fn distance(a: Point, b: Point) -> f64 {
    let d = subtract(a, b);
    dot(d, d).sqrt()
}

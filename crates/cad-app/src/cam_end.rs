//! Logical end-face reference geometry. Reference outlines never become cutting paths.
use crate::{
    cam::{CamModel, UnitId},
    cam_analysis::{ordered_unit_points, TubeSection},
    display::DisplayData,
};
use bevy_egui::egui;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Plane {
    pub origin: [f64; 3],
    pub slopes: [f64; 2],
}

impl Plane {
    pub fn x(&self, y: f64, z: f64) -> f64 {
        self.origin[0]
            + self.slopes[0] * (y - self.origin[1])
            + self.slopes[1] * (z - self.origin[2])
    }
    pub fn valid(&self) -> bool {
        self.origin
            .iter()
            .chain(&self.slopes)
            .all(|v| v.is_finite())
    }
    pub fn fit(points: &[[f64; 3]]) -> Result<Self, String> {
        if points.len() < 3 {
            return Err("片段不足以确定参考面，请选择更多片段或手动指定三点".into());
        }
        let mut origin = [0.0; 3];
        for p in points {
            for i in 0..3 {
                origin[i] += p[i] / points.len() as f64;
            }
        }
        let (mut yy, mut yz, mut zz, mut xy, mut xz) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for p in points {
            let (x, y, z) = (p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]);
            yy += y * y;
            yz += y * z;
            zz += z * z;
            xy += x * y;
            xz += x * z;
        }
        let determinant = yy * zz - yz * yz;
        if determinant <= 1e-12 * (yy * zz).max(1.0) {
            return Err("所选几何不能确定唯一端面，请手动指定不共线的三个参考点".into());
        }
        let plane = Self {
            origin,
            slopes: [
                (xy * zz - xz * yz) / determinant,
                (xz * yy - xy * yz) / determinant,
            ],
        };
        if !plane.valid() {
            return Err("参考面参数无效".into());
        }
        Ok(plane)
    }
    pub fn outline(&self, tube: &TubeSection) -> [[f64; 3]; 5] {
        let y = tube.half_y() * 1.1;
        let z = tube.half_z() * 1.1;
        [(-y, -z), (y, -z), (y, z), (-y, z), (-y, -z)].map(|(y, z)| {
            let (y, z) = (y + tube.center_y, z + tube.center_z);
            [self.x(y, z), y, z]
        })
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LogicalFace {
    pub members: BTreeSet<UnitId>,
    pub plane: Plane,
}

pub fn points(
    display: &DisplayData,
    cam: &CamModel,
    units: &BTreeSet<UnitId>,
) -> Result<Vec<[f64; 3]>, String> {
    let mut points = Vec::new();
    for id in units {
        let path = ordered_unit_points(display, cam, *id).ok_or("所选单元路径不完整")?;
        if path.len() < 2 {
            return Err("所选单元没有有效加工路径".into());
        }
        points.extend(path);
    }
    Ok(points)
}

pub struct Editor {
    pub units: BTreeSet<UnitId>,
    fitted: Result<Plane, String>,
    samples: Vec<[f64; 3]>,
    manual: bool,
    reference: [[f64; 3]; 3],
}

impl Editor {
    pub fn new(
        units: BTreeSet<UnitId>,
        display: &DisplayData,
        cam: &CamModel,
        tube: &TubeSection,
    ) -> Result<Self, String> {
        let samples = points(display, cam, &units)?;
        let fitted = Plane::fit(&samples);
        let x = samples.iter().map(|p| p[0] / samples.len() as f64).sum();
        let reference = fitted
            .as_ref()
            .map(|p| {
                let o = p.outline(tube);
                [o[0], o[1], o[3]]
            })
            .unwrap_or([
                [
                    x,
                    tube.center_y - tube.half_y(),
                    tube.center_z - tube.half_z(),
                ],
                [
                    x,
                    tube.center_y + tube.half_y(),
                    tube.center_z - tube.half_z(),
                ],
                [
                    x,
                    tube.center_y - tube.half_y(),
                    tube.center_z + tube.half_z(),
                ],
            ]);
        Ok(Self {
            units,
            samples,
            fitted,
            reference,
            manual: false,
        })
    }
    pub fn plane(&self) -> Result<Plane, String> {
        if self.manual {
            Plane::fit(&self.reference)
        } else {
            self.fitted.clone()
        }
    }
    pub fn ui(&mut self, ctx: &egui::Context) -> (bool, Option<Plane>) {
        let mut close = false;
        let mut applied = None;
        let modal = egui::Modal::new(egui::Id::new("logical_end_face")).show(ctx, |ui| {
            ui.set_width((ctx.viewport_rect().width() - 60.0).clamp(240.0, 540.0));
            ui.heading("作为同一个端面");
            ui.label(format!("{} 个成员，保留原路径与缺口", self.units.len()));
            ui.checkbox(&mut self.manual, "手动用三个参考点定义平面");
            if self.manual {
                egui::Grid::new("end_face_plane_points").show(ui, |ui| {
                    ui.label("世界坐标");
                    for title in ["X", "Y", "Z"] {
                        ui.label(title);
                    }
                    ui.end_row();
                    for (i, p) in self.reference.iter_mut().enumerate() {
                        ui.label(format!("点 {}", i + 1));
                        for v in p {
                            ui.add(egui::DragValue::new(v).speed(0.1));
                        }
                        ui.end_row();
                    }
                });
            }
            let plane = self.plane();
            match &plane {
                Ok(p) => {
                    let deviation = self
                        .samples
                        .iter()
                        .map(|v| (v[0] - p.x(v[1], v[2])).abs())
                        .fold(0.0, f64::max);
                    ui.label(format!("最大轴向偏差 {:.4} mm", deviation));
                    ui.small("画布参考面用于配对和补偿，不会补切缺口；请核对成员属于同一个端面。");
                }
                Err(error) => {
                    ui.colored_label(egui::Color32::LIGHT_RED, error);
                }
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(plane.is_ok(), egui::Button::new("应用逻辑端面"))
                    .clicked()
                {
                    applied = plane.ok();
                    close = true;
                }
                if ui.button("取消").clicked() {
                    close = true;
                }
            });
        });
        (close || modal.should_close(), applied)
    }
}

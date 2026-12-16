//! Passive timings of the user's own operations; no automatic benchmark workloads.
use bevy_egui::egui;
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Performance {
    pub open: bool,
    startup: BTreeMap<String, f64>,
    first_render: Arc<OnceLock<Duration>>,
    pub last: BTreeMap<String, f64>,
    pub points: usize,
    pub bytes: usize,
    pub candidates: usize,
    pub segments: usize,
    pub discarded: usize,
}
impl Performance {
    pub fn record_startup(&mut self, name: &str, elapsed: Duration) {
        self.startup.insert(name.into(), elapsed.as_secs_f64() * 1000.0);
    }
    pub fn track_first_frame(&self, app: &mut bevy::app::App, started: Instant) {
        use bevy::{
            ecs::schedule::common_conditions::run_once,
            prelude::*,
            render::{view::ViewTarget, Render, RenderApp, RenderSystems},
        };
        app.add_systems(
            Last,
            (move |mut state: ResMut<crate::ViewerState>| {
                state.performance.record_startup("启动至首帧主逻辑结束", started.elapsed());
                crate::startup_log::record("main: first frame logic complete");
            })
            .run_if(run_once),
        );
        // Rendering runs in a separate world. Never wait for the GPU on the UI thread.
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        let first_render = self.first_render.clone();
        render_app.add_systems(
            Render,
            (move |targets: Query<&ViewTarget>| {
                // A minimized window can run an empty render pass before its first real frame.
                if first_render.get().is_some() || !targets.iter().any(|t| t.out_texture().is_some()) {
                    return;
                }
                let _ = first_render.set(started.elapsed());
                crate::startup_log::record("render: first frame submitted");
                crate::graphics_backend::first_frame_submitted();
            })
            .after(RenderSystems::Render),
        );
    }
    pub fn record(&mut self, name: &str, start: Instant) {
        self.last
            .insert(name.into(), start.elapsed().as_secs_f64() * 1000.0);
    }
    pub fn paths(
        &mut self,
        display: &crate::display::DisplayData,
        machining: &crate::display::DisplayData,
    ) {
        self.points = display
            .paths
            .iter()
            .chain(&machining.paths)
            .map(|p| p.points.len())
            .sum();
        self.bytes = display
            .paths
            .iter()
            .chain(&machining.paths)
            .map(|p| p.points.capacity() * std::mem::size_of::<[f64; 3]>())
            .sum();
    }
    pub fn ui(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        const RENDER_TIME: &str = "启动至首次渲染提交结束";
        if !self.startup.contains_key(RENDER_TIME) {
            if let Some(&elapsed) = self.first_render.get() {
                self.record_startup(RENDER_TIME, elapsed);
            }
        }
        let mut open = self.open;
        egui::Window::new("性能记录").open(&mut open).default_width(460.0).show(ctx,|ui|{
            ui.label("记录本次实际操作的 CPU 耗时；没有自动运行测试或基准。");
            egui::Grid::new("performance_timings").striped(true).show(ui,|ui|{
                for (name,ms) in self.startup.iter().chain(&self.last){ui.label(name);ui.monospace(format!("{ms:.3} ms"));ui.end_row();}
            });
            ui.small("启动阶段有并行，耗时不能相加。首帧计时从进入主程序开始，不含系统加载 EXE 和屏幕实际显示的时间。");
            ui.separator();
            ui.label(format!("显示 + 加工路径点：{}；点容器容量约 {:.2} MiB",self.points,self.bytes as f64/(1024.0*1024.0)));
            ui.small("此容量只统计点数组，不是进程内存；未包含原生文档、历史、索引或 GPU。");
            ui.label(format!("本次拾取候选 {} / 索引线段 {}；丢弃过期结果 {} 次",self.candidates,self.segments,self.discarded));
            ui.small("绘制耗时指 CPU 提交 Gizmo，不代表 GPU 时间或帧率；真实大图结果请按相同视图和操作比较。");
            if ui.button("复制当前记录").clicked(){ctx.copy_text(format!("启动耗时(ms)：{:#?}\n操作耗时(ms)：{:#?}\n路径点={} 点容量={} bytes\n拾取候选={}/{} 过期结果={}",self.startup,self.last,self.points,self.bytes,self.candidates,self.segments,self.discarded));}
        });
        self.open = open;
    }
}

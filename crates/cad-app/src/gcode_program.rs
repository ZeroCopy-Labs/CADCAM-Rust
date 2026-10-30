//! Final physical lines and emitted, rounded motions; not an arbitrary NC interpreter.
use std::ops::Range;

use crate::cam_trajectory::{MachineMoveKind, MachinePose, TrajectoryUnitRange};

#[derive(Clone, Copy, Debug)]
pub enum BlockKind {
    FileHeader,
    FileFooter,
    UnitStart,
    UnitEnd,
    TypeHeader,
    LayerHeader,
    ColorHeader,
    TypeFooter,
    LayerFooter,
    ColorFooter,
    Movement,
    Plane,
}

impl BlockKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::FileHeader => "文件头",
            Self::FileFooter => "文件尾",
            Self::UnitStart => "单元开始",
            Self::UnitEnd => "单元结束",
            Self::TypeHeader => "类型前置",
            Self::LayerHeader => "图层前置",
            Self::ColorHeader => "颜色前置",
            Self::TypeFooter => "类型后置",
            Self::LayerFooter => "图层后置",
            Self::ColorFooter => "颜色后置",
            Self::Movement => "生成运动",
            Self::Plane => "圆弧平面",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Origin {
    pub range: Option<usize>,
    pub movement: Option<usize>,
    pub block: BlockKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Motion,
    NonMotion,
    Uninterpreted,
}

impl LineKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Motion => "已知生成运动",
            Self::NonMotion => "无运动代码",
            Self::Uninterpreted => "待解释：自定义运动或模态",
        }
    }
}

#[derive(Debug)]
pub struct ProgramLine {
    pub text: Range<usize>,
    pub origin: Origin,
    pub kind: LineKind,
    /// This line's emitted motion, if any.
    pub motion: Option<usize>,
    /// Last known emitted point; absent at an unknown instruction or before the first point.
    pub position: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
pub struct EmittedMove {
    /// Zero-based physical output line.
    pub line: usize,
    pub from: Option<MachinePose>,
    pub to: MachinePose,
    pub kind: MachineMoveKind,
}

#[derive(Default, Debug)]
pub struct Program {
    pub text: String,
    pub lines: Vec<ProgramLine>,
    pub steps: Vec<EmittedMove>,
    pub ranges: Vec<TrajectoryUnitRange>,
    /// Final physical movement line for each semantic motion (including expanded arcs).
    pub movement_lines: Vec<Option<usize>>,
    pub uninterpreted_count: usize,
}

impl Program {
    pub fn line_text(&self, index: usize) -> &str {
        &self.text[self.lines[index].text.clone()]
    }
}

pub struct Builder {
    pub program: Program,
    pub origin: Origin,
    ending: &'static str,
    decimals: usize,
    last_pose: Option<MachinePose>,
    last_step: Option<usize>,
    modal_known: bool,
}

impl Builder {
    pub fn new(
        ranges: &[TrajectoryUnitRange],
        movements: usize,
        lf: bool,
        decimals: usize,
    ) -> Self {
        Self {
            program: Program {
                ranges: ranges.to_vec(),
                movement_lines: vec![None; movements],
                ..Default::default()
            },
            origin: Origin {
                range: None,
                movement: None,
                block: BlockKind::FileHeader,
            },
            ending: if lf { "\n" } else { "\r\n" },
            decimals,
            last_pose: None,
            last_step: None,
            modal_known: true,
        }
    }

    pub fn set_block(&mut self, block: BlockKind) {
        self.origin.block = block;
    }

    pub fn block(&mut self, block: &str) {
        for line in block.lines().map(str::trim).filter(|l| !l.is_empty()) {
            self.custom_line(line);
        }
    }

    fn append(&mut self, text: &str, kind: LineKind, motion: Option<usize>) {
        let start = self.program.text.len();
        self.program.text.push_str(text);
        let end = self.program.text.len();
        self.program.text.push_str(self.ending);
        self.program.lines.push(ProgramLine {
            text: start..end,
            origin: self.origin,
            kind,
            motion,
            position: self.last_step,
        });
        if kind == LineKind::Uninterpreted {
            self.program.uninterpreted_count += 1;
        }
    }

    fn custom_line(&mut self, text: &str) {
        match classify(text) {
            Custom::NonMotion => self.append(text, LineKind::NonMotion, None),
            unknown => {
                self.last_pose = None;
                self.last_step = None;
                if matches!(unknown, Custom::UnknownMode) {
                    self.modal_known = false;
                }
                self.append(text, LineKind::Uninterpreted, None);
            }
        }
    }

    pub fn plane(&mut self, text: &str) {
        self.set_block(BlockKind::Plane);
        self.append(text, LineKind::NonMotion, None);
    }

    pub fn movement(
        &mut self,
        text: String,
        pose: MachinePose,
        kind: MachineMoveKind,
        standard: bool,
        arc_start: Option<MachinePose>,
    ) {
        self.set_block(BlockKind::Movement);
        if !standard || text.contains(['\r', '\n']) {
            for line in text.lines() {
                self.custom_line(line);
            }
        } else if !self.modal_known {
            self.last_pose = None;
            self.last_step = None;
            self.append(&text, LineKind::Uninterpreted, None);
        } else {
            let mut to = round_pose(pose, self.decimals);
            let kind = match kind {
                MachineMoveKind::Arc {
                    center,
                    clockwise,
                    plane,
                } => {
                    // G02/G03 emits XYZ and relative IJK; it does not emit A.
                    if let (Some(from), Some(source)) = (self.last_pose, arc_start) {
                        to.a = from.a;
                        let center = [
                            from.x + round(center[0] - source.x, self.decimals),
                            from.y + round(center[1] - source.y, self.decimals),
                            from.z + round(center[2] - source.z, self.decimals),
                        ];
                        MachineMoveKind::Arc {
                            center,
                            clockwise,
                            plane,
                        }
                    } else {
                        self.last_step = None;
                        self.last_pose = None;
                        self.append(&text, LineKind::Uninterpreted, None);
                        if let Some(i) = self.origin.movement {
                            self.program.movement_lines[i] = Some(self.program.lines.len() - 1);
                        }
                        return;
                    }
                }
                kind => kind,
            };
            let step = self.program.steps.len();
            self.program.steps.push(EmittedMove {
                line: self.program.lines.len(),
                from: self.last_pose,
                to,
                kind,
            });
            self.last_pose = Some(to);
            self.last_step = Some(step);
            self.append(&text, LineKind::Motion, Some(step));
        }
        if let Some(i) = self.origin.movement {
            self.program.movement_lines[i] = self.program.lines.len().checked_sub(1);
        }
    }
}

fn round(value: f64, decimals: usize) -> f64 {
    crate::gcode::format_number(value, decimals)
        .parse()
        .unwrap_or(value)
}

fn round_pose(p: MachinePose, decimals: usize) -> MachinePose {
    MachinePose {
        x: round(p.x, decimals),
        y: round(p.y, decimals),
        z: round(p.z, decimals),
        a: round(p.a, decimals),
    }
}

enum Custom {
    NonMotion,
    UnknownMove,
    UnknownMode,
}

/// Only a small explicit whitelist is considered non-positional. Unknown modes stay unknown.
fn classify(text: &str) -> Custom {
    let mut code = String::new();
    let mut comment = false;
    for c in text.chars() {
        if c == ';' && !comment {
            break;
        }
        if c == '(' {
            comment = true;
            continue;
        }
        if c == ')' {
            comment = false;
            continue;
        }
        if !comment && !c.is_whitespace() {
            code.push(c.to_ascii_uppercase());
        }
    }
    if comment {
        return Custom::UnknownMode;
    }
    if code.is_empty() || code == "%" {
        return Custom::NonMotion;
    }
    let mut words = Vec::new();
    let bytes = code.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_alphabetic() {
            return Custom::UnknownMode;
        }
        let letter = bytes[i] as char;
        let start = i + 1;
        i = start;
        while i < bytes.len() && !bytes[i].is_ascii_alphabetic() {
            i += 1;
        }
        let Ok(number) = code[start..i].parse::<f64>() else {
            return Custom::UnknownMode;
        };
        if !number.is_finite() {
            return Custom::UnknownMode;
        }
        words.push((letter, number));
    }
    let mut motion = false;
    for (letter, value) in words {
        let safe = match letter {
            'N' | 'F' | 'S' => true,
            'M' => [2., 3., 5., 7., 8., 9., 30.].contains(&value),
            'G' if value == 0. || value == 1. => {
                motion = true;
                true
            }
            'G' => [17., 18., 19., 21., 40., 49., 80., 90.].contains(&value),
            'X' | 'Y' | 'Z' | 'A' => {
                motion = true;
                true
            }
            _ => false,
        };
        if !safe {
            return Custom::UnknownMode;
        }
    }
    if motion {
        Custom::UnknownMove
    } else {
        Custom::NonMotion
    }
}

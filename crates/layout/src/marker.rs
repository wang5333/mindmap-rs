//! 标记的画法。
//!
//! 原版的标记图标是它的内置素材，不在文件里，也不能拷贝。这里的图形是本软件自己画的，
//! 只按标记 ID 的含义（优先级几、进度多少、什么颜色的旗子）来画。
//! 用简单的几何图元表示，导出和窗口照着画，结果一致。
//!
//! 优先级用色块加数字、任务进度用扇形，这两个思路参考了 MindCraft（MIT 许可，
//! Copyright (c) 2026 MindCraft Contributors）；图形和配色是重新做的。

use crate::Color;

/// 一个图元。坐标在边长为 1 的方格里，方格就是标记占的位置。
#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    Circle {
        center: (f32, f32),
        radius: f32,
        fill: Option<Color>,
        /// 描边的颜色和线宽。
        stroke: Option<(Color, f32)>,
    },
    /// 凸多边形。
    Polygon {
        points: Vec<(f32, f32)>,
        fill: Color,
    },
    Line {
        from: (f32, f32),
        to: (f32, f32),
        color: Color,
        width: f32,
    },
    /// 在方格正中的文字，`size` 是字号。
    Text {
        text: String,
        size: f32,
        color: Color,
    },
}

/// 一个标记的画法。
#[derive(Clone, Debug, PartialEq)]
pub struct MarkerArt {
    pub prims: Vec<Prim>,
    /// 本软件不认识这个标记，画的是占位的圆圈。
    pub placeholder: bool,
}

const WHITE: Color = Color::rgb(255, 255, 255);
const CENTER: (f32, f32) = (0.5, 0.5);
/// 图形本身的半径。外面留一圈白边，标记互相叠着时能分开。
const R: f32 = 0.375;

fn tint(name: &str) -> Option<Color> {
    Some(match name {
        "red" => Color::rgb(0xe5, 0x48, 0x4d),
        "orange" => Color::rgb(0xf2, 0x8c, 0x38),
        "yellow" => Color::rgb(0xe3, 0xb0, 0x0c),
        "green" => Color::rgb(0x2f, 0xa3, 0x6b),
        "blue" => Color::rgb(0x3b, 0x82, 0xf6),
        "purple" => Color::rgb(0x8b, 0x5c, 0xf6),
        "gray" | "grey" => Color::rgb(0x8a, 0x8f, 0x98),
        "dark-blue" => Color::rgb(0x1e, 0x4f, 0xb5),
        "dark-green" => Color::rgb(0x1c, 0x6b, 0x45),
        "dark-purple" => Color::rgb(0x5b, 0x34, 0xb0),
        "dark-gray" => Color::rgb(0x4a, 0x4f, 0x57),
        _ => return None,
    })
}

fn disc(fill: Color) -> Prim {
    Prim::Circle {
        center: CENTER,
        radius: R,
        fill: Some(fill),
        stroke: None,
    }
}

/// 以方格中心为圆心、`radius` 为半径、从正上方顺时针转 `turn` 圈的点。
fn on_circle(turn: f32, radius: f32) -> (f32, f32) {
    let angle = std::f32::consts::TAU * turn;
    (0.5 + angle.sin() * radius, 0.5 - angle.cos() * radius)
}

fn priority(level: u8) -> Vec<Prim> {
    let fill = match level {
        1 => "red",
        2 => "orange",
        3 => "yellow",
        4 => "green",
        5 => "blue",
        6 => "purple",
        _ => "gray",
    };
    vec![
        disc(tint(fill).unwrap_or(Color::BLACK)),
        Prim::Text {
            text: level.to_string(),
            size: 0.5,
            color: WHITE,
        },
    ]
}

/// 任务进度，`eighths` 是完成了八分之几。
fn progress(eighths: u8) -> Vec<Prim> {
    let ink = Color::rgb(0x2f, 0xa3, 0x6b);
    if eighths >= 8 {
        let stroke = |from, to| Prim::Line {
            from,
            to,
            color: WHITE,
            width: 0.09,
        };
        return vec![
            disc(ink),
            stroke((0.32, 0.5), (0.45, 0.63)),
            stroke((0.45, 0.63), (0.69, 0.37)),
        ];
    }
    let mut prims = vec![Prim::Circle {
        center: CENTER,
        radius: R,
        fill: Some(WHITE),
        stroke: Some((ink, 0.07)),
    }];
    // 扇形拆成小三角，每个都是凸的。
    let slices = u16::from(eighths) * 4;
    for i in 0..slices {
        let (a, b) = (f32::from(i) / 32.0, f32::from(i + 1) / 32.0);
        prims.push(Prim::Polygon {
            points: vec![CENTER, on_circle(a, R), on_circle(b, R)],
            fill: ink,
        });
    }
    prims
}

fn flag(color: Color) -> Vec<Prim> {
    vec![
        Prim::Line {
            from: (0.3, 0.16),
            to: (0.3, 0.86),
            color,
            width: 0.08,
        },
        Prim::Polygon {
            points: vec![(0.3, 0.18), (0.82, 0.36), (0.3, 0.56)],
            fill: color,
        },
    ]
}

fn star(color: Color) -> Vec<Prim> {
    // 五角星不是凸的：拆成中间的五边形和五个尖角。
    let inner: Vec<(f32, f32)> = (0..5)
        .map(|i| on_circle((f32::from(i as u8) + 0.5) / 5.0, R * 0.42))
        .collect();
    let mut prims = vec![Prim::Polygon {
        points: inner.clone(),
        fill: color,
    }];
    for i in 0..5usize {
        let tip = on_circle(i as f32 / 5.0, R * 1.05);
        prims.push(Prim::Polygon {
            points: vec![inner[(i + 4) % 5], tip, inner[i]],
            fill: color,
        });
    }
    prims
}

fn person(color: Color) -> Vec<Prim> {
    let shoulders: Vec<(f32, f32)> = (0..=8)
        .map(|i| {
            let turn = -0.25 + f32::from(i as u8) / 16.0;
            let (x, y) = on_circle(turn, 0.3);
            (x, y + 0.36)
        })
        .collect();
    vec![
        Prim::Circle {
            center: (0.5, 0.33),
            radius: 0.15,
            fill: Some(color),
            stroke: None,
        },
        Prim::Polygon {
            points: shoulders,
            fill: color,
        },
    ]
}

fn tag(color: Color) -> Vec<Prim> {
    vec![
        Prim::Polygon {
            points: vec![
                (0.16, 0.3),
                (0.62, 0.3),
                (0.86, 0.5),
                (0.62, 0.7),
                (0.16, 0.7),
            ],
            fill: color,
        },
        Prim::Circle {
            center: (0.66, 0.5),
            radius: 0.05,
            fill: Some(WHITE),
            stroke: None,
        },
    ]
}

/// 按标记 ID 给出画法。不认识的 ID 画一个空心圆圈，并标明是占位。
pub fn marker_art(id: &str) -> MarkerArt {
    // 本软件自创的内部标记：笔记图标与已取消任务（不属于原版标记体系）。
    if id == "mm-note" {
        let ink = Color::rgb(0x5b, 0x8d, 0xd9);
        return MarkerArt {
            prims: vec![
                Prim::Polygon {
                    points: vec![(0.22, 0.16), (0.78, 0.16), (0.78, 0.84), (0.22, 0.84)],
                    fill: Color::rgb(0xff, 0xf6, 0xd6),
                },
                Prim::Line {
                    from: (0.22, 0.16),
                    to: (0.78, 0.16),
                    color: ink,
                    width: 0.06,
                },
                Prim::Line {
                    from: (0.3, 0.38),
                    to: (0.7, 0.38),
                    color: ink,
                    width: 0.06,
                },
                Prim::Line {
                    from: (0.3, 0.56),
                    to: (0.7, 0.56),
                    color: ink,
                    width: 0.06,
                },
                Prim::Line {
                    from: (0.3, 0.74),
                    to: (0.58, 0.74),
                    color: ink,
                    width: 0.06,
                },
            ],
            placeholder: false,
        };
    }
    if id == "mm-task-cancelled" {
        let gray = Color::rgb(0x8a, 0x8f, 0x98);
        return MarkerArt {
            prims: vec![
                disc(gray),
                Prim::Line {
                    from: (0.34, 0.34),
                    to: (0.66, 0.66),
                    color: WHITE,
                    width: 0.09,
                },
                Prim::Line {
                    from: (0.66, 0.34),
                    to: (0.34, 0.66),
                    color: WHITE,
                    width: 0.09,
                },
            ],
            placeholder: false,
        };
    }
    let known = match id.split_once('-') {
        Some(("priority", level)) => level.parse::<u8>().ok().map(priority),
        Some(("task", step)) => match step {
            "start" => Some(0),
            "oct" => Some(1),
            "quarter" => Some(2),
            "3oct" => Some(3),
            "half" => Some(4),
            "5oct" => Some(5),
            "3quar" => Some(6),
            "7oct" => Some(7),
            "done" => Some(8),
            _ => None,
        }
        .map(progress),
        Some(("flag", color)) => tint(color).map(flag),
        Some(("star", color)) => tint(color).map(star),
        Some(("people", color)) => tint(color).map(person),
        Some(("tag", color)) => tint(color).map(tag),
        _ => None,
    };
    let placeholder = known.is_none();
    let mut prims = vec![Prim::Circle {
        center: CENTER,
        radius: 0.5,
        fill: Some(WHITE),
        stroke: None,
    }];
    prims.extend(known.unwrap_or_else(|| {
        vec![Prim::Circle {
            center: CENTER,
            radius: R * 0.8,
            fill: None,
            stroke: Some((Color::rgb(0x8a, 0x8f, 0x98), 0.08)),
        }]
    }));
    MarkerArt { prims, placeholder }
}

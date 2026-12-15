//! 画主题外形和分支线要用的几何。导出和窗口都从这里取，画出来才一致。

use crate::{Placed, Rect, Side};
use mm_style::{LineClass, Shape};

/// 主题的轮廓。
#[derive(Clone, Debug, PartialEq)]
pub enum Outline {
    /// 圆角矩形，`radius` 为 0 就是直角。
    RoundRect {
        radius: f32,
    },
    Ellipse,
    /// 按顺序连起来的多边形顶点。
    Polygon(Vec<(f32, f32)>),
    /// 没有边框和填充，只在底边画一条线。
    Underline,
}

/// 主题外形的轮廓。还不会画的形状按圆角矩形画。
pub fn outline(shape: Shape, rect: Rect) -> Outline {
    let (l, t, r, b) = (rect.x, rect.y, rect.right(), rect.bottom());
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.center_y());
    match shape {
        Shape::Rect => Outline::RoundRect { radius: 0.0 },
        Shape::RoundedRect | Shape::Other => Outline::RoundRect {
            radius: (rect.h * 0.25).min(8.0),
        },
        Shape::Pill => Outline::RoundRect {
            radius: rect.h / 2.0,
        },
        Shape::Underline => Outline::Underline,
        Shape::Ellipse => Outline::Ellipse,
        Shape::Diamond => Outline::Polygon(vec![(cx, t), (r, cy), (cx, b), (l, cy)]),
        Shape::Hexagon => {
            let inset = slant(rect);
            Outline::Polygon(vec![
                (l + inset, t),
                (r - inset, t),
                (r, cy),
                (r - inset, b),
                (l + inset, b),
                (l, cy),
            ])
        }
        Shape::Parallelogram => {
            let inset = slant(rect);
            Outline::Polygon(vec![(l + inset, t), (r, t), (r - inset, b), (l, b)])
        }
    }
}

/// 六边形、平行四边形的斜边在水平方向占多宽。
pub(crate) fn slant(rect: Rect) -> f32 {
    rect.h * 0.3
}

/// 为了让文字不压到斜边或弧线，各外形要在文字盒子外再加多大。
/// 返回放大后的宽高。比例是本软件自己定的，未经原版确认。
pub(crate) fn grow(shape: Shape, w: f32, h: f32) -> (f32, f32) {
    match shape {
        Shape::Ellipse => (w * 1.42, h * 1.42),
        Shape::Diamond => (w * 1.5, h * 3.0),
        Shape::Hexagon | Shape::Parallelogram => (w + h * 0.6, h),
        Shape::Pill => (w + h * 0.3, h),
        _ => (w, h),
    }
}

/// 一条分支线。
#[derive(Clone, Debug, PartialEq)]
pub enum Connector {
    /// 三次贝塞尔曲线的四个控制点。
    Curve([(f32, f32); 4]),
    /// 折线。`rounded` 表示拐角要圆。
    Polyline {
        points: Vec<(f32, f32)>,
        rounded: bool,
    },
}

/// 从父主题连到子主题的线。走法取父主题的样式。
pub fn connector(parent: &Placed, node: &Placed) -> Connector {
    let (x1, x2) = match node.side {
        Side::Left => (parent.rect.x, node.rect.right()),
        _ => (parent.rect.right(), node.rect.x),
    };
    let (y1, y2) = (parent.anchor_y(), node.anchor_y());
    let mid = (x1 + x2) / 2.0;
    match parent.style.line_class {
        LineClass::Curve | LineClass::Other => {
            Connector::Curve([(x1, y1), (mid, y1), (mid, y2), (x2, y2)])
        }
        LineClass::Straight => Connector::Polyline {
            points: vec![(x1, y1), (x2, y2)],
            rounded: false,
        },
        class => Connector::Polyline {
            points: vec![(x1, y1), (mid, y1), (mid, y2), (x2, y2)],
            rounded: class == LineClass::RoundedElbow,
        },
    }
}

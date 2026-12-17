//! 画布概览与视口定位，共用当前画布的布局。
use crate::canvas::View;
use eframe::egui::{self, Color32, Rect, Sense, Stroke, StrokeKind, Vec2};
use mm_layout::{Rect as LayoutRect, SheetLayout};

pub(crate) struct Overview {
    pub frame: Rect,
    pub viewport: Rect,
    scale: f32,
    offset: Vec2,
}

impl Overview {
    /// 按布局和视口的并集等比缩放，窗口太小时跳过。
    pub(crate) fn new(area: Rect, bounds: LayoutRect, view: View) -> Option<Self> {
        let size = (area.size() * 0.4).min(egui::vec2(200.0, 132.0));
        if size.min_elem() < 20.0 {
            return None;
        }
        let frame = Rect::from_min_size(area.max - size - Vec2::splat(10.0), size);
        // 世界视口中心 = -pan / zoom
        let world_center = -view.pan / view.zoom;
        // 视口尺寸 = area.size() / zoom
        let viewport_size = area.size() / view.zoom;
        let viewport_rect = Rect::from_center_size(world_center.to_pos2(), viewport_size);

        // 并集：布局边界 ∪ 世界视口
        let layout_rect = Rect::from_two_pos(
            egui::pos2(bounds.x, bounds.y),
            egui::pos2(bounds.x + bounds.w, bounds.y + bounds.h),
        );
        let union = layout_rect.union(viewport_rect);

        // 缩略比例：等比适应，留 6px 边距
        let inner = frame.shrink(6.0);
        let scale_x = inner.width() / union.width();
        let scale_y = inner.height() / union.height();
        let scale = scale_x.min(scale_y);

        let offset = inner.center().to_vec2() - union.center().to_vec2() * scale;
        let viewport = Rect::from_center_size(
            (world_center * scale + offset).to_pos2(),
            viewport_size * scale,
        );
        Some(Self {
            frame,
            viewport,
            scale,
            offset,
        })
    }

    /// 绘制小地图：底板、连线、节点、半透明视口描边。
    pub(crate) fn paint(&self, ui: &egui::Ui, layout: &SheetLayout) {
        let painter = ui.painter_at(self.frame);

        // 底板
        painter.rect_filled(self.frame, 4.0, Color32::from_gray(30));
        painter.rect_stroke(
            self.frame,
            4.0,
            Stroke::new(1.0, Color32::from_gray(60)),
            StrokeKind::Inside,
        );

        // 连线：node.parent -> node
        for node in &layout.nodes {
            if let Some(parent) = node.parent.and_then(|i| layout.nodes.get(i)) {
                let p1 = self.world_to_overview_rect(parent.rect).center();
                let p2 = self.world_to_overview_rect(node.rect).center();
                painter.line_segment([p1, p2], Stroke::new(1.0, Color32::from_gray(100)));
            }
        }

        // 节点
        for node in &layout.nodes {
            let r = self.world_to_overview_rect(node.rect);
            painter.rect_filled(r, 2.0, Color32::from_gray(180));
        }

        // 半透明视口描边
        painter.rect_stroke(
            self.viewport,
            2.0,
            Stroke::new(2.0, Color32::from_rgba_unmultiplied(100, 180, 255, 160)),
            StrokeKind::Inside,
        );
    }

    pub(crate) fn navigate(&self, ui: &egui::Ui, view: &mut View) {
        let response = ui.interact(
            self.frame,
            ui.scope_id().with("overview"),
            Sense::click_and_drag(),
        );
        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            let world = self.overview_to_world(pos);
            view.pan = -world.to_vec2() * view.zoom;
        }

        // 视口移出布局边缘会改变缩略比例，单次拖动沿用起拖时的比例。
        let scale = self.scale;
        if response.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().data_mut(|data| {
                data.insert_temp(response.id, scale);
            });
        }

        if response.dragged_by(egui::PointerButton::Primary) {
            let cached_scale = ui
                .ctx()
                .data(|data| data.get_temp::<f32>(response.id).unwrap_or(scale));
            Self::drag_pan(view, response.drag_delta(), cached_scale);
        }
    }

    fn drag_pan(view: &mut View, delta: egui::Vec2, scale: f32) {
        view.pan -= delta * view.zoom / scale;
    }
    /// 世界坐标 → 小地图坐标。
    fn world_to_overview(&self, world: egui::Pos2) -> egui::Pos2 {
        egui::pos2(
            world.x * self.scale + self.offset.x,
            world.y * self.scale + self.offset.y,
        )
    }

    /// 世界矩形 → 小地图矩形。
    fn world_to_overview_rect(&self, r: LayoutRect) -> Rect {
        Rect::from_min_size(
            self.world_to_overview(egui::pos2(r.x, r.y)),
            egui::vec2(r.w * self.scale, r.h * self.scale),
        )
    }

    /// 小地图坐标 → 世界坐标（逆映射）。
    fn overview_to_world(&self, pos: egui::Pos2) -> egui::Pos2 {
        egui::pos2(
            (pos.x - self.offset.x) / self.scale,
            (pos.y - self.offset.y) / self.scale,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overview_drag_distance() {
        let mut view = View {
            zoom: 2.0,
            pan: egui::vec2(100.0, 50.0),
            ..Default::default()
        };
        let initial_pan = view.pan;
        let initial_zoom = view.zoom;

        let delta = egui::vec2(10.0, 5.0);
        let scale = 0.25_f32;

        // 第一帧拖拽
        Overview::drag_pan(&mut view, delta, scale);
        let pan_after_first = view.pan;
        let expected_first = egui::vec2(20.0, 10.0);
        assert!((pan_after_first - expected_first).length() < 1e-4);
        assert!((view.zoom - initial_zoom).abs() < 1e-6);

        // 第二帧拖拽
        Overview::drag_pan(&mut view, delta, scale);
        let pan_after_second = view.pan;
        let expected_second = egui::vec2(-60.0, -30.0);
        assert!((pan_after_second - expected_second).length() < 1e-4);
        assert!((view.zoom - initial_zoom).abs() < 1e-6);

        // 多帧量化距离：总位移等于单帧位移的倍数
        let total_delta = pan_after_second - initial_pan;
        let single_delta = pan_after_first - initial_pan;
        assert!((total_delta - single_delta * 2.0).length() < 1e-4);
    }

    #[test]
    fn overview_projects_viewport_and_inverts_points() -> Result<(), &'static str> {
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        let bounds = LayoutRect {
            x: -1000.0,
            y: -600.0,
            w: 2000.0,
            h: 1200.0,
        };
        let view = View {
            pan: Vec2::new(100.0, 50.0),
            zoom: 2.0,
            fit_requested: false,
        };
        let ov = Overview::new(area, bounds, view).ok_or("没有小地图")?;
        // 188 / 2000 为缩略比例，视口在世界坐标中宽400、高300。
        assert!((ov.viewport.size() - egui::vec2(37.6, 28.2)).length() < 0.001);
        assert!(
            (ov.viewport.center() - ov.frame.center() + egui::vec2(4.7, 2.35)).length() < 0.001
        );
        assert!(ov.frame.contains_rect(ov.viewport));
        let world = egui::pos2(250.0, 300.0);
        let mapped = ov.world_to_overview(world);
        let back = ov.overview_to_world(mapped);
        assert!((back - world).length() < 0.01);
        let far = View {
            pan: Vec2::splat(5000.0),
            ..view
        };
        let ov = Overview::new(area, bounds, far).ok_or("远离布局")?;
        assert!(ov.frame.contains_rect(ov.viewport));
        assert!(ov.frame.contains_rect(ov.world_to_overview_rect(bounds)));
        Ok(())
    }
}

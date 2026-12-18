//! 画布：把布局结果画出来，处理选中、拖动、缩放和就地编辑。

use crate::{Action, App};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use mm_format_xmind::Access;
use mm_layout::{Placed, SheetLayout};
use serde_json::{Value, json};

const SELECTION: Color32 = Color32::from_rgb(0x2f, 0x7b, 0xf6);
/// 一级分支及其子树的配色，按分支轮换。和 SVG 导出用的是同一组。
const MIN_ZOOM: f32 = 0.1;
const MAX_ZOOM: f32 = 4.0;
const BADGE_RADIUS: f32 = 7.0;
const BADGE_GAP: f32 = 11.0;

/// 画布的平移和缩放。屏幕坐标 = 画布中心 + `pan` + 文档坐标 × `zoom`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub pan: Vec2,
    pub zoom: f32,
    pub(crate) fit_requested: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            pan: Vec2::ZERO,
            zoom: 1.0,
            fit_requested: false,
        }
    }
}

impl View {
    /// 缩放。`anchor` 是相对画布中心的屏幕位置，缩放前后它指向文档里的同一点。
    pub fn zoom_by(&mut self, factor: f32, anchor: Option<Vec2>) {
        self.set_zoom(self.zoom * factor, anchor);
    }
    pub(crate) fn set_zoom(&mut self, zoom: f32, anchor: Option<Vec2>) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let anchor = anchor.unwrap_or(Vec2::ZERO);
        self.pan = anchor - (anchor - self.pan) * (zoom / self.zoom);
        self.zoom = zoom;
    }

    pub(crate) fn to_screen(self, center: Pos2, rect: mm_layout::Rect) -> Rect {
        Rect::from_min_size(
            center + self.pan + Vec2::new(rect.x, rect.y) * self.zoom,
            Vec2::new(rect.w, rect.h) * self.zoom,
        )
    }
}

/// 拖动主题时，松手会落在哪里。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drop {
    Child(usize),
    Before(usize),
    After(usize),
}

pub(crate) enum Drag {
    Pan,
    BoxSelect {
        origin: Pos2,
    },
    Topic {
        node: usize,
        key: mm_model::TopicKey,
        origin: Vec2,
    },
    /// W8：拖拽创建专区（文档坐标）。
    ZoneCreate {
        origin: (f32, f32),
        current: (f32, f32),
    },
    /// W8：拖动专区手柄调整大小（文档坐标）。
    ZoneResize {
        zone: String,
        handle: crate::relzone_canvas::ZoneHandle,
        /// 锁定的纵横比（lockRatio 开启时的原宽高比）。
        ratio: Option<f32>,
        current: (f32, f32, f32, f32),
    },
    /// W8：拖动关系线控制点（文档坐标）。
    RelControl {
        rel: String,
        point: &'static str,
        anchor: (f32, f32),
        live: (f32, f32),
    },
    /// W8：拖动外框范围手柄。
    BoundaryEdge {
        parent: mm_model::TopicKey,
        parent_id: String,
        boundary: String,
        is_start: bool,
    },
}

/// 概要范围的两个拖动手柄：一个改起点，一个改终点。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SummaryEdge {
    Start,
    End,
}

/// 还没松手的一次概要范围拖动。`start`/`end` 是手指当前位置对应的范围。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SummaryEdgeDrag {
    pub summary: mm_model::TopicKey,
    pub edge: SummaryEdge,
    pub start: usize,
    pub end: usize,
}

/// 概要范围手柄的几何。坐标都是文档坐标。
/// `vertical` 为真表示被覆盖的子主题竖着排（左右生长的结构），括号线是一条竖线。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SummaryGeometry {
    pub start: usize,
    pub end: usize,
    pub vertical: bool,
    /// 括号线：竖线时是 x，横线时是 y。
    pub bar: f32,
    /// 被覆盖子主题分支盒靠括号一侧的边。
    pub near: f32,
    /// 沿子主题排列方向的两端（竖排时是上下，横排时是左右）。
    pub low: f32,
    pub high: f32,
}

impl SummaryGeometry {
    /// 起点手柄（按子主题顺序的第一个）的文档坐标。
    pub(crate) fn start_point(self) -> (f32, f32) {
        if self.vertical {
            (self.bar, self.low)
        } else {
            (self.low, self.bar)
        }
    }

    /// 终点手柄（按子主题顺序的最后一个）的文档坐标。
    pub(crate) fn end_point(self) -> (f32, f32) {
        if self.vertical {
            (self.bar, self.high)
        } else {
            (self.high, self.bar)
        }
    }
}

/// 画在画布上的概要范围手柄半径（文档坐标，随缩放一起变）。
pub(crate) const SUMMARY_HANDLE_RADIUS: f32 = 6.0;

/// 按布局给的图元画一个标记。`origin` 是方格的左上角，`cell` 是它的边长。
fn paint_marker(painter: &egui::Painter, origin: Pos2, cell: f32, id: &str) {
    use mm_layout::Prim;
    let at = |p: (f32, f32)| origin + Vec2::new(p.0, p.1) * cell;
    for prim in mm_layout::marker_art(id).prims {
        match prim {
            Prim::Circle {
                center,
                radius,
                fill,
                stroke,
            } => {
                painter.circle(
                    at(center),
                    radius * cell,
                    fill.map_or(Color32::TRANSPARENT, color32),
                    stroke.map_or(Stroke::NONE, |(c, w)| Stroke::new(w * cell, color32(c))),
                );
            }
            Prim::Polygon { points, fill } => {
                painter.add(egui::Shape::convex_polygon(
                    points.into_iter().map(at).collect(),
                    color32(fill),
                    Stroke::NONE,
                ));
            }
            Prim::Line {
                from,
                to,
                color,
                width,
            } => {
                painter.line_segment(
                    [at(from), at(to)],
                    Stroke::new(width * cell, color32(color)),
                );
            }
            Prim::Text { text, size, color } => {
                if size * cell >= 3.0 {
                    painter.text(
                        at((0.5, 0.5)),
                        egui::Align2::CENTER_CENTER,
                        text,
                        egui::FontId::proportional(size * cell),
                        color32(color),
                    );
                }
            }
        }
    }
}

/// 一张图片最多多少字节、边长最多多少像素。超过的不载入，画占位框。
const IMAGE_MAX_BYTES: usize = 64 * 1024 * 1024;
const IMAGE_MAX_SIDE: u32 = 8192;

fn decode(bytes: &[u8]) -> Option<egui::ColorImage> {
    if bytes.len() > IMAGE_MAX_BYTES {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(IMAGE_MAX_SIDE);
    limits.max_image_height = Some(IMAGE_MAX_SIDE);
    reader.limits(limits);
    let pixels = reader.decode().ok()?.to_rgba8();
    let size = [pixels.width() as usize, pixels.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(
        size,
        pixels.as_raw(),
    ))
}

fn color32(color: mm_layout::Color) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a)
}

impl App {
    /// 把画面上用到、还没载入的图片从文件包里读出来。
    fn load_textures(&mut self, ctx: &egui::Context, layout: &SheetLayout) {
        if self.textures_epoch != self.epoch {
            self.textures.clear();
            self.textures_epoch = self.epoch;
        }
        for node in &layout.nodes {
            let Some(entry) = node.image.as_ref().and_then(|picture| picture.entry()) else {
                continue;
            };
            if self.textures.contains_key(entry) {
                continue;
            }
            let texture = self
                .session
                .package()
                .entry_bytes(entry)
                .ok()
                .flatten()
                .and_then(|bytes| decode(&bytes))
                .map(|image| ctx.load_texture(entry, image, egui::TextureOptions::LINEAR));
            self.textures.insert(entry.to_string(), texture);
        }
    }

    pub(crate) fn canvas(&mut self, ui: &mut egui::Ui) {
        let area = ui.available_rect_before_wrap();
        self.canvas_area = area;
        let response = ui.allocate_rect(area, Sense::click_and_drag());
        let painter = ui.painter_at(area);
        let Some(layout) = self.layout.take() else {
            painter.rect_filled(area, 0.0, Color32::WHITE);
            return;
        };
        // W8：关系线/专区/外框的画布几何（与导出同规则，纯读文档与布局）。
        let rz_rels =
            crate::relzone_canvas::sheet_relationships(self.session.doc(), self.sheet, &layout);
        let rz_zones = crate::relzone_canvas::sheet_zones(self.session.doc(), self.sheet);
        let rz_boundaries = crate::relzone_canvas::sheet_boundaries(self.session.doc(), &layout);
        self.load_textures(ui.ctx(), &layout);
        let center = area.center();

        self.place_view(&layout, area);
        let overview = self.session.view().zen.is_none() && self.session.view().overview;
        if overview
            && let Some(map) = crate::overview::Overview::new(area, layout.bounds, self.view)
        {
            map.navigate(ui, &mut self.view);
        }
        let view = self.view;
        let editable = matches!(self.session.access(), Access::Editable);
        let pointer = ui
            .input(|i| i.pointer.interact_pos())
            .filter(|pos| area.contains(*pos));
        let hit = pointer.and_then(|pos| hit_node(&layout, view, center, pos));
        let on_badge = pointer.and_then(|pos| self.hit_badge(&layout, view, center, pos));
        let summary_hit = if editable {
            pointer.and_then(|pos| self.summary_handle_at(&layout, view, center, pos))
        } else {
            None
        };
        if summary_hit.is_some() && self.summary_edge_drag.is_none() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }

        // 滚动平移，捏合或按住 Command 滚动缩放。
        if response.hovered() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
            self.view.pan += scroll;
            if (zoom - 1.0).abs() > f32::EPSILON {
                self.view.zoom_by(zoom, pointer.map(|pos| pos - center));
            }
        }

        if response.clicked() || response.secondary_clicked() {
            self.commit_edit();
            if let (Some(index), true) = (on_badge, response.clicked()) {
                if let Some(id) = self.id_of(layout.nodes[index].topic) {
                    self.run("topic.setFolded", json!({ "topic": id }));
                }
            } else if summary_hit.is_none() {
                let next = hit.and_then(|index| self.id_of(layout.nodes[index].topic));
                let reclicked = self.session.floating_toolbar_mode() == "reclick"
                    && response.clicked()
                    && !response.double_clicked()
                    && next.is_some()
                    && self.selected() == next.as_deref();
                // W8：未命中主题时按层序命中专区（标题框或本体），选中用于显示手柄。
                self.zone_selected = if next.is_none() {
                    pointer.and_then(|pos| {
                        let w = (pos - center - view.pan) / view.zoom;
                        crate::relzone_canvas::zone_hit_at(&rz_zones, w.x, w.y).map(|(id, _)| id)
                    })
                } else {
                    None
                };
                self.select_one(next);
                self.toolbar_reclicked = reclicked;
            }
        }
        if response.double_clicked()
            && let Some(id) = hit.and_then(|index| self.id_of(layout.nodes[index].topic))
        {
            self.start_edit(&id, None);
        }

        // 从按下点判断手势，越过拖动阈值时指针可能已移到另一个主题上。
        if response.drag_started()
            && let Some(pos) = ui.input(|i| i.pointer.press_origin())
        {
            let node = hit_node(&layout, view, center, pos);
            let summary = if editable && response.drag_started_by(egui::PointerButton::Primary) {
                self.summary_handle_at(&layout, view, center, pos)
                    .zip(self.selected_key())
                    .and_then(|(edge, summary)| {
                        let (_, _, start, end) = self.session.doc().summary_range(summary).ok()?;
                        Some(SummaryEdgeDrag {
                            summary,
                            edge,
                            start,
                            end,
                        })
                    })
            } else {
                None
            };
            self.summary_edge_drag = summary;
            if self.summary_edge_drag.is_some() {
                self.commit_edit();
            } else if response.drag_started_by(egui::PointerButton::Primary)
                && ui.input(|i| i.modifiers.shift)
                && node.is_none()
                && self.hit_badge(&layout, view, center, pos).is_none()
            {
                if !self.is_typing() && !self.typing_text(ui.ctx()) {
                    self.drag = Some(Drag::BoxSelect { origin: pos });
                }
            } else {
                // W8：relzone 手势判定（纯加法）——优先级：控制点 > 选中专区手柄 > 外框手柄 > 专区工具创建。
                // 全部换算成文档坐标判定；命中其一就不再落入主题拖动/平移。
                let wpos = (pos - center - view.pan) / view.zoom;
                let wp = (wpos.x, wpos.y);
                let primary = response.drag_started_by(egui::PointerButton::Primary);
                let rel_drag = (editable && primary)
                    .then(|| crate::relzone_canvas::rel_control_handle_at(&rz_rels, wp.0, wp.1))
                    .flatten()
                    .and_then(|(rel, point)| {
                        let (_, geo) = rz_rels.iter().find(|(id, _)| *id == rel)?;
                        let anchor = if point == "0" { geo.end1 } else { geo.end2 };
                        Some(Drag::RelControl {
                            rel,
                            point,
                            anchor,
                            live: wp,
                        })
                    });
                let zone_resize_drag = rel_drag
                    .is_none()
                    .then(|| {
                        if !(editable && primary) || node.is_some() {
                            return None;
                        }
                        let zsel = self.zone_selected.as_deref()?;
                        let zone = rz_zones.iter().find(|z| z.id == zsel)?;
                        let (hit_id, handle) = crate::relzone_canvas::zone_handle_at(
                            std::slice::from_ref(zone),
                            wp.0,
                            wp.1,
                        )?;
                        if hit_id != zsel {
                            return None;
                        }
                        let ratio = self
                            .session
                            .doc()
                            .sheets()
                            .get(self.sheet)?
                            .extra
                            .get("zones")?
                            .as_array()?
                            .iter()
                            .find(|z| z.get("id").and_then(serde_json::Value::as_str) == Some(zsel))
                            .and_then(|z| z.get("lockRatio"))
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false)
                            .then_some(zone.body.w / zone.body.h.max(0.001));
                        let geo = crate::relzone_canvas::zone_resize_geometry(
                            zone.body,
                            handle,
                            wp,
                            ratio.is_some(),
                        );
                        Some(Drag::ZoneResize {
                            zone: zsel.to_string(),
                            handle,
                            ratio,
                            current: geo,
                        })
                    })
                    .flatten();
                let boundary_drag = (rel_drag.is_none()
                    && zone_resize_drag.is_none()
                    && editable
                    && primary)
                    .then(|| crate::relzone_canvas::boundary_handle_at(&rz_boundaries, wp.0, wp.1))
                    .flatten()
                    .and_then(|(parent, boundary, is_start)| {
                        let parent_id = self.id_of(parent)?;
                        Some(Drag::BoundaryEdge {
                            parent,
                            parent_id,
                            boundary,
                            is_start,
                        })
                    });
                let zone_create_drag = (rel_drag.is_none()
                    && zone_resize_drag.is_none()
                    && boundary_drag.is_none()
                    && editable
                    && primary
                    && self.zone_tool
                    && node.is_none())
                .then_some(Drag::ZoneCreate {
                    origin: wp,
                    current: wp,
                });

                if let Some(drag) = rel_drag
                    .or(zone_resize_drag)
                    .or(boundary_drag)
                    .or(zone_create_drag)
                {
                    self.commit_edit();
                    self.drag = Some(drag);
                } else {
                    self.commit_edit();
                    self.drag = Some(match node {
                        Some(node)
                            if node > 0
                                && editable
                                && response.drag_started_by(egui::PointerButton::Primary) =>
                        {
                            Drag::Topic {
                                node,
                                key: layout.nodes[node].topic,
                                origin: (pos - center - view.pan) / view.zoom,
                            }
                        }
                        _ => Drag::Pan,
                    });
                }
            }
        }
        let mut drop = None;
        let mut preview = None;
        let mut marquee = None;
        match &mut self.drag {
            Some(Drag::BoxSelect { origin }) => {
                marquee = response
                    .interact_pointer_pos()
                    .map(|p| Rect::from_two_pos(*origin, area.clamp(p)));
            }
            Some(Drag::Pan) => self.view.pan += response.drag_delta(),
            Some(Drag::Topic { node, key, origin }) => {
                if let Some(pos) = pointer
                    && let Some(source) = layout.nodes.get(*node).filter(|n| n.topic == *key)
                {
                    let delta = (pos - center - self.view.pan) / self.view.zoom - *origin;
                    // 先序布局中除了中心主题，只有自由分支的根没有连向父级的线。
                    let floating = source.parent.is_none();
                    if !floating {
                        drop = drop_target(&layout, self.view, center, pos, *node);
                    }
                    preview = Some((*node, delta, floating));
                }
            }
            // W8：拖动过程中的实时状态更新（预览在绘制阶段按状态画出）。
            Some(Drag::ZoneCreate { origin: _, current }) => {
                if let Some(pos) = pointer {
                    let w = (pos - center - self.view.pan) / self.view.zoom;
                    *current = (w.x, w.y);
                }
            }
            Some(Drag::ZoneResize {
                zone,
                handle,
                ratio,
                current,
            }) => {
                if let Some(pos) = pointer
                    && let Some(z) = rz_zones.iter().find(|z| z.id == *zone)
                {
                    let w = (pos - center - self.view.pan) / self.view.zoom;
                    *current = crate::relzone_canvas::zone_resize_geometry(
                        z.body,
                        *handle,
                        (w.x, w.y),
                        ratio.is_some(),
                    );
                }
            }
            Some(Drag::RelControl { live, .. }) => {
                if let Some(pos) = pointer {
                    let w = (pos - center - self.view.pan) / self.view.zoom;
                    *live = (w.x, w.y);
                }
            }
            Some(Drag::BoundaryEdge { .. }) => {}
            None => {}
        }
        if let Some(drag) = self.summary_edge_drag.as_mut()
            && let Some(pos) = pointer
            && let Some(index) = summary_child_at(
                self.session.doc(),
                &layout,
                drag.summary,
                world_at(center, self.view, pos),
            )
        {
            match drag.edge {
                SummaryEdge::Start => drag.start = index.min(drag.end),
                SummaryEdge::End => drag.end = index.max(drag.start),
            }
        }
        // 未经原版确认：拖到对侧空白处调整分界，落在主题上仍按原来的拖放规则处理。
        let side_count = preview.and_then(|(node, _, floating)| {
            if floating || hit.is_some() || on_badge.is_some() {
                return None;
            }
            self.side_drop(
                &layout,
                node,
                view.to_screen(center, layout.nodes.first()?.rect),
                pointer?,
            )
        });
        if response.drag_stopped_by(egui::PointerButton::Primary)
            && let Some((node, delta, floating)) = preview.take()
        {
            if floating && let Some(id) = self.id_of(layout.nodes[node].topic) {
                if self
                    .run("topic.move", json!({"topic":id,"dx":delta.x,"dy":delta.y}))
                    .is_some()
                {
                    self.select_one(Some(id));
                    ui.ctx().request_repaint();
                }
            } else if let Some(target) = drop.take() {
                self.move_topic(&layout, node, target);
            } else if let Some(count) = side_count {
                self.run(
                    "structure.unbalancedRightCount",
                    json!({"sheet":self.sheet,"count":count}),
                );
                ui.ctx().request_repaint();
            }
        }
        // 松手后走和滑杆同一条命令，撤销重做照样生效。必须在清空拖动状态之前处理。
        if response.drag_stopped_by(egui::PointerButton::Primary)
            && let Some(drag) = self.summary_edge_drag.take()
            && let Some(id) = self.id_of(drag.summary)
        {
            self.run(
                "summary.resize",
                json!({"topic": id, "start": drag.start, "end": drag.end}),
            );
            ui.ctx().request_repaint();
        }
        // W8：relzone 拖动的松手执行（纯加法）——全部走命令注册表，撤销重做一致。
        if response.drag_stopped_by(egui::PointerButton::Primary) {
            match self.drag.take() {
                Some(Drag::ZoneCreate { origin, current }) => {
                    if let Some(mut args) =
                        crate::relzone_canvas::zone_drag_create_args(origin, current)
                    {
                        // 成员 = 中心落入矩形的主题（纯函数换算，与布局一致）。
                        let items = crate::relzone_canvas::topics_in_rect(
                            self.session.doc(),
                            &layout,
                            (origin.0, origin.1, current.0, current.1),
                        );
                        if let Some(obj) = args.as_object_mut() {
                            obj.insert("items".into(), serde_json::json!(items));
                        }
                        let ran = self.run("zone.createByDrag", args);
                        if ran.is_some() {
                            self.zone_tool = false;
                            ui.ctx().request_repaint();
                        }
                    } else {
                        // 形不成有效矩形：恢复拖动状态机为空。
                    }
                }
                Some(Drag::ZoneResize { zone, current, .. }) => {
                    let args = crate::relzone_canvas::zone_resize_args(&zone, current);
                    if self.run("zone.resize", args).is_some() {
                        ui.ctx().request_repaint();
                    }
                }
                Some(Drag::RelControl {
                    rel,
                    point,
                    anchor,
                    live,
                }) => {
                    let args = crate::relzone_canvas::rel_drag_control_point_args(
                        &rel, point, anchor, live,
                    );
                    if self.run("rel.dragControlPoint", args).is_some() {
                        ui.ctx().request_repaint();
                    }
                }
                Some(Drag::BoundaryEdge {
                    parent,
                    parent_id,
                    boundary,
                    is_start,
                }) => {
                    if let Some(pos) = pointer {
                        let w = (pos - center - view.pan) / view.zoom;
                        if let Some(index) = crate::relzone_canvas::boundary_drag_index(
                            self.session.doc(),
                            &layout,
                            parent,
                            (w.x, w.y),
                        ) {
                            // 读当前范围，只改被拖的一端。
                            if let Some(b) = rz_boundaries.iter().find(|b| b.file_id == boundary)
                                && let Some((cur_start, cur_end)) = b.range
                            {
                                let (start, end) = if is_start {
                                    (index.min(cur_end), cur_end)
                                } else {
                                    (cur_start, index.max(cur_start))
                                };
                                let args = crate::relzone_canvas::boundary_resize_args(
                                    &parent_id, &boundary, start, end,
                                );
                                if self.run("boundary.resize", args).is_some() {
                                    ui.ctx().request_repaint();
                                }
                            }
                        }
                    }
                }
                other => {
                    // 非 relzone 拖动：物归原主（后续逻辑不依赖它，平移/框选无需处理）。
                    self.drag = other;
                }
            }
        }
        if !response.dragged() {
            self.drag = None;
            self.summary_edge_drag = None;
        }

        // egui 的连续点击计数跨画布共享，必须确认两次都命中同页空白。
        let mut insert_at = None;
        if ui.input(|i| i.pointer.any_click()) {
            let previous = self.blank_click.take();
            if editable
                && response.clicked()
                && hit.is_none()
                && on_badge.is_none()
                && let Some(pointer) = pointer
            {
                if response.double_clicked()
                    && previous.is_some_and(|(prev_epoch, prev_sheet, prev_pos)| {
                        prev_epoch == self.epoch
                            && prev_sheet == self.sheet
                            && prev_pos.distance(pointer) <= 6.0
                    })
                {
                    insert_at = Some(pointer);
                } else {
                    self.blank_click = Some((self.epoch, self.sheet, pointer));
                }
            }
        }
        response.context_menu(|ui| {
            let mut chosen = None;
            let has = self.selected.is_some();
            self.highlight_controls(ui);
            if editable
                && self
                    .selected_topic()
                    .and_then(mm_session::commands::attachment_entry)
                    .is_some()
            {
                for (label, action) in [
                    ("另存附件…", Action::SaveAttachment),
                    ("移除附件", Action::RemoveAttachment),
                ] {
                    if ui.button(label).clicked() {
                        chosen = Some(action);
                        ui.close();
                    }
                }
            }
            if self
                .selected_topic()
                .and_then(mm_session::commands::topic_image_entry)
                .is_some()
                && ui.button("预览图片").clicked()
            {
                chosen = Some(Action::PreviewImage);
                ui.close();
            }
            if editable
                && self
                    .selected_topic()
                    .and_then(mm_session::commands::topic_image_entry)
                    .is_some()
                && ui.button("另存主题图片…").clicked()
            {
                chosen = Some(Action::SaveTopicImage);
                ui.close();
            }
            if !has && editable && ui.button("插入自由主题").clicked() {
                insert_at = egui::Popup::position_of_id(
                    ui.ctx(),
                    egui::Popup::context_menu(&response).get_id(),
                );
                ui.close();
            }
            for (label, enabled, action) in [
                ("定位中心主题", true, Action::GoToCentral),
                ("插入子主题", editable, Action::AddChild),
                (
                    "插入同级主题",
                    editable && has,
                    Action::AddSibling { before: false },
                ),
                ("编辑标题", editable && has, Action::StartEdit),
                ("折叠或展开", editable && has, Action::ToggleFold),
                ("删除", editable && has, Action::Delete),
            ] {
                if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                    chosen = Some(action);
                    ui.close();
                }
            }
            if let Some(action) = chosen {
                self.perform(action);
            }
        });

        self.paint(ui, &painter, &layout, area, drop);
        // W8：关系线 + 控制点/手柄 + 拖动预览画在主题节点之上。
        {
            let point = |x: f32, y: f32| center + self.view.pan + Vec2::new(x, y) * self.view.zoom;
            let live_rel = match &self.drag {
                Some(Drag::RelControl {
                    rel, point, live, ..
                }) => Some((rel.as_str(), *point, *live)),
                _ => None,
            };
            let create_preview = match &self.drag {
                Some(Drag::ZoneCreate { origin, current }) => {
                    let r = crate::relzone_canvas::zone_drag_preview_rect(*origin, *current);
                    Some(egui::Rect::from_min_max(
                        point(r.x, r.y),
                        point(r.right(), r.bottom()),
                    ))
                }
                _ => None,
            };
            let resize_preview = match &self.drag {
                Some(Drag::ZoneResize { current, .. }) => Some(*current),
                _ => None,
            };
            if self.zen_colors().is_none() {
                crate::relzone_canvas::paint_overlay(
                    &painter,
                    self.session.doc(),
                    self.sheet,
                    &layout,
                    point,
                    self.view.zoom,
                    self.zone_selected.as_deref(),
                    &rz_rels,
                    live_rel,
                    create_preview,
                    resize_preview,
                );
            }
        }
        let summary_preview = self.summary_edge_drag.and_then(|drag| {
            summary_geometry(
                self.session.doc(),
                &layout,
                drag.summary,
                drag.start,
                drag.end,
            )
        });
        self.paint_summary_handles(ui, &layout, area, summary_preview);
        if let Some((idx, delta, floating)) = preview {
            let source = &layout.nodes[idx];
            let moving = self
                .view
                .to_screen(center, source.rect)
                .translate(delta * self.view.zoom);
            if floating {
                painter.rect_stroke(moving, 4.0, Stroke::new(1.5, SELECTION), StrokeKind::Inside);
            }
            if self.session.show_guideline() {
                // 先序排列，排除随拖动一起移动的整棵子树。
                let rest = layout.nodes[idx + 1..]
                    .iter()
                    .skip_while(|n| n.depth > source.depth);
                let targets = layout.nodes[..idx]
                    .iter()
                    .chain(rest)
                    .map(|n| self.view.to_screen(center, n.rect))
                    .filter(|r| area.intersects(*r));
                for line in guide_lines(moving, targets) {
                    painter.line_segment(line, Stroke::new(1.0, Color32::from_rgb(212, 57, 145)));
                }
            }
        }
        if let (Some(count), Some(pos)) = (side_count, pointer) {
            painter.text(
                pos + egui::vec2(0.0, -20.0),
                egui::Align2::CENTER_BOTTOM,
                format!("右侧 {count} 个主分支"),
                egui::FontId::proportional(14.0),
                SELECTION,
            );
        }
        if let Some(rect) = marquee {
            painter.rect(
                rect,
                0.0,
                SELECTION.gamma_multiply(0.12),
                Stroke::new(1.0, SELECTION),
                StrokeKind::Inside,
            );
        }
        self.title_editor(ui, &layout, center);
        self.floating_toolbar(ui, &layout, area);
        if self.session.add_topic_button() {
            self.add_button(ui, &layout, area);
        }
        // 缩放或平移后按本帧的视口重算，保持指示框和画布同步。
        if overview
            && let Some(map) = crate::overview::Overview::new(area, layout.bounds, self.view)
        {
            map.paint(ui, &layout);
        }
        self.layout = Some(layout);
        // 等本帧旧布局的标题编辑器结束，再开始编辑新主题。
        if let Some(at) = insert_at {
            self.add_floating(at);
            ui.ctx().request_repaint();
        }
        // 布局归还后再调用命令，使用实际量字的主题边界。
        if response.drag_stopped_by(egui::PointerButton::Primary)
            && let Some(rect) = marquee.filter(Rect::is_positive)
        {
            let a = (rect.min - center - view.pan) / view.zoom;
            let b = (rect.max - center - view.pan) / view.zoom;
            self.run(
                "select.boxSelect",
                json!({"x1":a.x,"y1":a.y,"x2":b.x,"y2":b.y}),
            );
            ui.ctx().request_repaint();
        }
    }

    /// 菜单等本帧排版后执行，连接窗口的命令使用已显示的布局。
    pub(crate) fn fit_map(
        &mut self,
        bounds: mm_layout::Rect,
        area: Rect,
    ) -> Result<Value, mm_session::CommandError> {
        let mut args = mm_session::commands::Args::new();
        args.insert("sheet".into(), json!(self.sheet));
        args.insert("width".into(), json!(area.width().floor() as u64));
        args.insert("height".into(), json!(area.height().floor() as u64));
        args.insert("contentWidth".into(), json!(bounds.w.ceil() as u64));
        args.insert("contentHeight".into(), json!(bounds.h.ceil() as u64));
        let value = self.session.run("view.fitMap", &args)?;
        let zoom = value["zoom"]
            .as_f64()
            .ok_or_else(|| mm_session::CommandError::Internal("适应画布未返回比例".into()))?
            as f32;
        self.view.zoom = zoom;
        self.view.pan = -Vec2::new(bounds.x + bounds.w / 2.0, bounds.y + bounds.h / 2.0) * zoom;
        self.view.fit_requested = false;
        self.center_root = false;
        self.reveal = None;
        Ok(value)
    }

    /// 处理「居中」「适应窗口」「把某个主题移进画面」这几种一次性的视图调整。
    fn place_view(&mut self, layout: &SheetLayout, area: Rect) {
        if self.view.fit_requested {
            self.view.fit_requested = false;
            if let Err(error) = self.fit_map(layout.bounds, area) {
                self.status = Some(error.to_string());
            }
        }
        if self.center_root
            && let Some(root) = layout.nodes.first()
        {
            self.center_root = false;
            self.view.pan = -Vec2::new(
                root.rect.x + root.rect.w / 2.0,
                root.rect.y + root.rect.h / 2.0,
            ) * self.view.zoom;
        }
        if let Some(id) = self.reveal.take()
            && let Some(key) = self.session.doc().find(&id)
            && let Some(node) = layout.nodes.iter().find(|n| n.topic == key)
        {
            let on_screen = self.view.to_screen(area.center(), node.rect);
            if !area.shrink(24.0).contains_rect(on_screen) {
                self.view.pan = -Vec2::new(
                    node.rect.x + node.rect.w / 2.0,
                    node.rect.y + node.rect.h / 2.0,
                ) * self.view.zoom;
            }
        }
    }

    fn floating_toolbar(&mut self, ui: &mut egui::Ui, layout: &SheetLayout, area: Rect) {
        let mode = self.session.floating_toolbar_mode();
        if mode == "never" || (mode == "reclick" && !self.toolbar_reclicked) {
            return;
        }

        if self.selection_count() != 1
            || self.editing.is_some()
            || self.drag.is_some()
            || !matches!(self.session.access(), Access::Editable)
        {
            return;
        }

        let Some(key) = self.selected_key() else {
            return;
        };
        let Some(id) = self.id_of(key) else { return };

        let Some(node) = layout.nodes.iter().find(|n| n.topic == key) else {
            return;
        };

        let node_screen = self.view.to_screen(area.center(), node.rect);

        // 概览面板打开时计算避让区域
        let mut avoid = Rect::NOTHING;
        if self.session.view().zen.is_none()
            && self.session.view().overview
            && let Some(o) = crate::overview::Overview::new(area, layout.bounds, self.view)
        {
            avoid = o.frame;
        }

        const BAR_W: f32 = 216.0;
        const BAR_H: f32 = 32.0;
        const GAP: f32 = 26.0;

        if !area.intersects(node_screen) || area.width() < BAR_W {
            return;
        }
        let x = node_screen
            .center()
            .x
            .max(area.left() + BAR_W / 2.)
            .min(area.right() - BAR_W / 2.);
        let Some(bar_rect) = [node_screen.top() - GAP - BAR_H, node_screen.bottom() + GAP]
            .into_iter()
            .map(|y| Rect::from_min_size(egui::pos2(x - BAR_W / 2., y), Vec2::new(BAR_W, BAR_H)))
            .find(|r| {
                area.contains_rect(*r)
                    && !r.intersects(avoid)
                    && !layout
                        .nodes
                        .iter()
                        .any(|n| self.view.to_screen(area.center(), n.rect).intersects(*r))
            })
        else {
            return;
        };
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("floating_toolbar", key))
                .max_rect(bar_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );

        // 绘制浮条背景
        child.painter().rect(
            bar_rect,
            6.0,
            child.visuals().panel_fill,
            child.visuals().window_stroke,
            StrokeKind::Inside,
        );

        let buttons: [(&str, &str); 3] = [
            ("快捷样式", "style"),
            ("快捷图标", "marker"),
            ("快捷笔记", "note"),
        ];

        child.spacing_mut().item_spacing.x = 3.;
        for (label, action) in buttons {
            if child
                .add_sized([69., 28.], egui::Button::new(label))
                .clicked()
            {
                self.run(
                    "topic.floatingToolbar",
                    json!({ "topic": id, "action": action }),
                );
            }
        }
    }
    fn add_button(&mut self, ui: &mut egui::Ui, layout: &SheetLayout, area: Rect) {
        if !matches!(self.session.access(), Access::Editable)
            || self.selection_count() != 1
            || self.editing.is_some()
            || self.drag.is_some()
            || self.selected_topic().is_none_or(|t| t.order_locked)
        {
            return;
        }
        let Some(parent_key) = self.selected_key() else {
            return;
        };
        let Some(node) = layout.nodes.iter().find(|n| n.topic == parent_key) else {
            return;
        };
        let screen_rect = self.view.to_screen(area.center(), node.rect);

        // 小地图区域（仅当概览开启时参与碰撞检测）
        let overview_frame: Option<egui::Rect> =
            if self.session.view().zen.is_none() && self.session.view().overview {
                crate::overview::Overview::new(area, layout.bounds, self.view).map(|o| o.frame)
            } else {
                None
            };

        // 候选位置：右上、左上、右下、左下
        let candidates = [
            egui::pos2(screen_rect.right() + 12.0, screen_rect.top() - 12.0),
            egui::pos2(screen_rect.left() - 12.0, screen_rect.top() - 12.0),
            egui::pos2(screen_rect.right() + 12.0, screen_rect.bottom() + 12.0),
            egui::pos2(screen_rect.left() - 12.0, screen_rect.bottom() + 12.0),
        ];

        let Some(btn_rect) = candidates
            .iter()
            .map(|&c| Rect::from_center_size(c, Vec2::splat(20.0)))
            .find(|r| {
                area.contains_rect(*r)
                    && overview_frame.is_none_or(|o| !o.intersects(*r))
                    && !layout.nodes.iter().any(|n| {
                        let (x, y) = n.badge_center(BADGE_GAP);
                        let badge =
                            area.center() + self.view.pan + Vec2::new(x, y) * self.view.zoom;
                        self.view.to_screen(area.center(), n.rect).intersects(*r)
                            || ((n.hidden > 0 || (n.topic == parent_key && self.has_children(n)))
                                && r.expand((BADGE_RADIUS + 2.) * self.view.zoom)
                                    .contains(badge))
                    })
            })
        else {
            return;
        };
        let center = btn_rect.center();
        let painter = ui.painter_at(area);
        let response = ui
            .interact(
                btn_rect,
                ui.scope_id().with(("topic_add_button", parent_key)),
                Sense::click_and_drag(),
            )
            .on_hover_text("追加子主题");
        painter.circle_filled(center, 10.0, SELECTION);
        for delta in [Vec2::X * 5., Vec2::Y * 5.] {
            painter.line_segment(
                [center - delta, center + delta],
                Stroke::new(2.0, Color32::WHITE),
            );
        }
        if response.clicked()
            && let Some(parent) = self.selected.as_ref()
            && let Some(result) = self.run("topic.addByButton", json!({"parent":parent}))
        {
            self.edit_new(&result);
        }
    }

    fn has_children(&self, node: &Placed) -> bool {
        self.session
            .doc()
            .topic(node.topic)
            .is_some_and(|topic| !topic.children().is_empty())
    }

    fn hit_badge(
        &self,
        layout: &SheetLayout,
        view: View,
        center: Pos2,
        pos: Pos2,
    ) -> Option<usize> {
        let world = (pos - center - view.pan) / view.zoom;
        layout.nodes.iter().position(|node| {
            let (x, y) = node.badge_center(BADGE_GAP);
            (world.x - x).abs() <= BADGE_RADIUS + 2.0
                && (world.y - y).abs() <= BADGE_RADIUS + 2.0
                && self.has_children(node)
        })
    }

    fn side_drop(
        &self,
        layout: &SheetLayout,
        node: usize,
        root_rect: Rect,
        pos: Pos2,
    ) -> Option<usize> {
        let source = layout.nodes.get(node)?;
        if source.parent != Some(0) {
            return None;
        }
        let root = self.session.doc().topic(layout.nodes.first()?.topic)?;
        mm_session::commands::auto_balance(root)?;
        let i = root.children().iter().position(|c| *c == source.topic)?;
        let cuts = mm_layout::map_cuts(root);
        match source.side {
            mm_layout::Side::Right if pos.x < root_rect.left() => {
                cuts.iter().rev().copied().find(|&c| c <= i)
            }
            mm_layout::Side::Left if pos.x > root_rect.right() => {
                cuts.iter().copied().find(|&c| c > i)
            }
            _ => None,
        }
    }

    fn move_topic(&mut self, layout: &SheetLayout, node: usize, target: Drop) {
        let id_at = |index: usize| layout.nodes.get(index).and_then(|n| self.id_of(n.topic));
        let Some(topic) = id_at(node) else { return };
        let args = match target {
            Drop::Child(parent) => {
                id_at(parent).map(|parent| json!({ "topic": topic, "parent": parent }))
            }
            Drop::Before(sibling) | Drop::After(sibling) => {
                let parent = layout
                    .nodes
                    .get(sibling)
                    .and_then(|n| n.parent)
                    .and_then(id_at);
                let key = if matches!(target, Drop::Before(_)) {
                    "before"
                } else {
                    "after"
                };
                parent.zip(id_at(sibling)).map(
                    |(parent, sibling)| json!({ "topic": topic, "parent": parent, key: sibling }),
                )
            }
        };
        if let Some(args) = args {
            self.run("topic.move", args);
            self.select_one(Some(topic));
        }
    }

    fn paint(
        &self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        layout: &SheetLayout,
        area: Rect,
        drop: Option<Drop>,
    ) {
        let view = self.view;
        let center = area.center();
        let doc = self.session.doc();
        let point = |x: f32, y: f32| center + view.pan + Vec2::new(x, y) * view.zoom;
        let line = (1.5 * view.zoom).clamp(0.6, 3.0);
        let selected = self.selected_key();
        let editing = self.editing.as_ref().and_then(|edit| doc.find(&edit.topic));

        let zen = self.zen_colors();
        painter.rect_filled(area, 0.0, zen.map_or(color32(layout.background), |p| p[0]));
        let to_pos = |p: (f32, f32)| point(p.0, p.1);
        // W8：专区（按层序）与外框体画在最底层，主题节点之前（与 SVG 导出同序）。
        if zen.is_none() {
            crate::relzone_canvas::paint_underlay(
                painter,
                self.session.doc(),
                self.sheet,
                layout,
                point,
                view.zoom,
            );
        }

        for link in &layout.links {
            let stroke = Stroke::new(
                (link.width * view.zoom).clamp(0.6, 12.0),
                zen.map_or(color32(link.color), |p| p[3]),
            );
            match &link.shape {
                mm_layout::Connector::Curve(points) => {
                    let points = points.map(to_pos);
                    // 两端都在画面外同一侧的连线不用画。
                    if !area.intersects(Rect::from_two_pos(points[0], points[3]).expand(2.0)) {
                        continue;
                    }
                    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                        points,
                        false,
                        Color32::TRANSPARENT,
                        stroke,
                    ));
                }
                mm_layout::Connector::Polyline { points, .. } => {
                    let points: Vec<Pos2> = points.iter().copied().map(to_pos).collect();
                    if !area.intersects(Rect::from_points(&points).expand(2.0)) {
                        continue;
                    }
                    painter.add(egui::Shape::line(points, stroke));
                }
                mm_layout::Connector::Path(segments) => {
                    let mut at = Pos2::ZERO;
                    for segment in segments {
                        match *segment {
                            mm_layout::Seg::Move(p) => at = to_pos(p),
                            mm_layout::Seg::Line(p) => {
                                let to = to_pos(p);
                                painter.line_segment([at, to], stroke);
                                at = to;
                            }
                            mm_layout::Seg::Quad(control, p) => {
                                let to = to_pos(p);
                                painter.add(
                                    egui::epaint::QuadraticBezierShape::from_points_stroke(
                                        [at, to_pos(control), to],
                                        false,
                                        Color32::TRANSPARENT,
                                        stroke,
                                    ),
                                );
                                at = to;
                            }
                        }
                    }
                }
            }
        }

        let mut faded = painter.clone();
        faded.multiply_opacity(0.28);
        for node in &layout.nodes {
            let rect = view.to_screen(center, node.rect);
            if !area.intersects(rect.expand(24.0 * view.zoom)) {
                continue;
            }
            let painter = if self.is_dimmed(node.topic) {
                &faded
            } else {
                painter
            };
            let style = &node.style;
            let color = zen.map_or(color32(style.line_color), |p| p[3]);
            let fill = zen.map_or_else(
                || style.fill.map_or(Color32::TRANSPARENT, color32),
                |p| p[1],
            );
            let border = match style.border_color {
                Some(border) if style.border_width > 0.0 => Stroke::new(
                    (style.border_width * view.zoom).clamp(0.6, 12.0),
                    zen.map_or(color32(border), |p| p[3]),
                ),
                _ => Stroke::NONE,
            };
            let mut radius = 8.0 * view.zoom;
            match mm_layout::outline(style.shape, node.rect) {
                mm_layout::Outline::RoundRect { radius: r } => {
                    radius = r * view.zoom;
                    painter.rect(rect, radius, fill, border, StrokeKind::Inside);
                }
                mm_layout::Outline::Ellipse => {
                    painter.add(egui::epaint::EllipseShape {
                        center: rect.center(),
                        radius: rect.size() / 2.0,
                        fill,
                        stroke: border,
                        angle: 0.0,
                    });
                }
                mm_layout::Outline::Polygon(points) => {
                    painter.add(egui::Shape::convex_polygon(
                        points.into_iter().map(to_pos).collect(),
                        fill,
                        border,
                    ));
                }
                mm_layout::Outline::Underline => {
                    painter.line_segment(
                        [rect.left_bottom(), rect.right_bottom()],
                        Stroke::new((style.line_width * view.zoom).clamp(0.6, 12.0), color),
                    );
                }
            }
            let text_color = zen.map_or(color32(style.text_color), |p| p[2]);

            let font = node.font_size * view.zoom;
            if font >= 3.0
                && editing != Some(node.topic)
                && let Some(topic) = doc.topic(node.topic)
            {
                painter.text(
                    view.to_screen(center, node.absolute(node.text)).center(),
                    egui::Align2::CENTER_CENTER,
                    topic.title_str(),
                    egui::FontId::proportional(font),
                    text_color,
                );
            }

            if let Some(picture) = &node.image {
                let slot = view.to_screen(center, node.absolute(picture.rect));
                let texture = picture
                    .entry()
                    .and_then(|entry| self.textures.get(entry))
                    .and_then(Option::as_ref);
                match texture {
                    Some(texture) => {
                        // 等比放进给它的位置里。
                        let size = texture.resolution_vec2();
                        let scale = (slot.width() / size.x).min(slot.height() / size.y);
                        painter.image(
                            texture.id(),
                            Rect::from_center_size(slot.center(), size * scale),
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    None => {
                        painter.rect_stroke(
                            slot,
                            2.0,
                            Stroke::new(1.0, text_color.gamma_multiply(0.3)),
                            StrokeKind::Inside,
                        );
                    }
                }
            }
            // 排在前面的标记画在上层，所以倒着画。
            for marker in node.markers.iter().rev() {
                let cell = marker.size * view.zoom;
                let origin = rect.min + Vec2::new(marker.x, marker.y) * view.zoom;
                paint_marker(painter, origin, cell, &marker.id);
            }

            if selected == Some(node.topic) || self.multiple.contains(&node.topic) {
                painter.rect_stroke(
                    rect.expand(3.0),
                    radius + 3.0,
                    Stroke::new(2.0, SELECTION),
                    StrokeKind::Outside,
                );
            }

            // 折叠标记：折叠时显示藏起来的数量，展开时只在选中的主题上显示。
            let folded = node.hidden > 0;
            if folded || (selected == Some(node.topic) && self.has_children(node)) {
                let (x, y) = node.badge_center(BADGE_GAP);
                let at = point(x, y);
                let r = BADGE_RADIUS * view.zoom;
                painter.circle(at, r, Color32::WHITE, Stroke::new(line.min(1.5), color));
                let label = if folded {
                    node.hidden.to_string()
                } else {
                    "−".to_string()
                };
                if r >= 4.0 {
                    painter.text(
                        at,
                        egui::Align2::CENTER_CENTER,
                        label,
                        egui::FontId::proportional(r * 1.2),
                        color,
                    );
                }
            }
        }

        if let Some(drop) = drop {
            let stroke = Stroke::new(2.5, SELECTION);
            match drop {
                Drop::Child(index) => {
                    if let Some(node) = layout.nodes.get(index) {
                        painter.rect_stroke(
                            view.to_screen(center, node.rect).expand(4.0),
                            10.0 * view.zoom,
                            stroke,
                            StrokeKind::Outside,
                        );
                    }
                }
                Drop::Before(index) | Drop::After(index) => {
                    if let Some(node) = layout.nodes.get(index) {
                        let rect = view.to_screen(center, node.rect);
                        let y = if matches!(drop, Drop::Before(_)) {
                            rect.top() - 5.0
                        } else {
                            rect.bottom() + 5.0
                        };
                        painter.line_segment(
                            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
                            stroke,
                        );
                    }
                }
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }

    /// 指针是否落在选中概要的起点或终点拖动手柄上。
    fn summary_handle_at(
        &self,
        layout: &SheetLayout,
        view: View,
        center: Pos2,
        pos: Pos2,
    ) -> Option<SummaryEdge> {
        let summary = self.selected_key()?;
        let (_, _, start, end) = self.session.doc().summary_range(summary).ok()?;
        let geometry = summary_geometry(self.session.doc(), layout, summary, start, end)?;
        let world = world_at(center, view, pos);
        let within = |(x, y): (f32, f32)| {
            let (dx, dy) = (world.x - x, world.y - y);
            dx * dx + dy * dy <= (SUMMARY_HANDLE_RADIUS + 4.0).powi(2)
        };
        if within(geometry.start_point()) {
            Some(SummaryEdge::Start)
        } else if within(geometry.end_point()) {
            Some(SummaryEdge::End)
        } else {
            None
        }
    }

    /// 在概要范围的两端画拖动手柄。正在拖时按 `preview` 的临时范围画。
    fn paint_summary_handles(
        &self,
        ui: &egui::Ui,
        layout: &SheetLayout,
        area: Rect,
        preview: Option<SummaryGeometry>,
    ) {
        if !matches!(self.session.access(), Access::Editable) {
            return;
        }
        let Some(summary) = self.selected_key() else {
            return;
        };
        let geometry = match preview {
            Some(geometry) => geometry,
            None => {
                let Ok((_, _, start, end)) = self.session.doc().summary_range(summary) else {
                    return;
                };
                match summary_geometry(self.session.doc(), layout, summary, start, end) {
                    Some(geometry) => geometry,
                    None => return,
                }
            }
        };
        let center = area.center();
        let view = self.view;
        let at = |x: f32, y: f32| center + view.pan + Vec2::new(x, y) * view.zoom;
        let stroke = Stroke::new((1.5 * view.zoom).clamp(1.0, 3.0), SELECTION);
        let (sx, sy) = geometry.start_point();
        let (ex, ey) = geometry.end_point();
        // 括号：从被覆盖子主题的边缘伸到括号线，沿括号线连到另一端，再伸回去。
        let points = if geometry.vertical {
            vec![
                at(geometry.near, sy),
                at(geometry.bar, sy),
                at(geometry.bar, ey),
                at(geometry.near, ey),
            ]
        } else {
            vec![
                at(sx, geometry.near),
                at(sx, geometry.bar),
                at(ex, geometry.bar),
                at(ex, geometry.near),
            ]
        };
        ui.painter().add(egui::Shape::line(points, stroke));
        let radius = SUMMARY_HANDLE_RADIUS * view.zoom;
        for point in [at(sx, sy), at(ex, ey)] {
            ui.painter()
                .circle(point, radius, SELECTION, Stroke::new(1.5, Color32::WHITE));
        }
    }

    /// 正在编辑标题时，在主题的位置放一个输入框。中文输入法通过它工作。
    fn title_editor(&mut self, ui: &mut egui::Ui, layout: &SheetLayout, center: Pos2) {
        let Some(mut edit) = self.editing.take() else {
            return;
        };
        let node = self
            .session
            .doc()
            .find(&edit.topic)
            .and_then(|key| layout.nodes.iter().find(|n| n.topic == key));
        let Some(node) = node else {
            // 主题不在画面上（比如在折叠的分支里），放弃这次编辑。
            return;
        };
        use egui::{Key, KeyboardShortcut, Modifiers};
        let view = self.view;
        let rect = view.to_screen(center, node.rect);

        // 这几个键要赶在输入框之前拿走。Shift+Enter 留给输入框换行。
        let (enter, escape, tab) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
                i.consume_key(Modifiers::NONE, Key::Tab),
            )
        });

        let width = rect.width().max(140.0 * view.zoom);
        let editor = egui::TextEdit::multiline(&mut edit.text)
            .font(egui::FontId::proportional(node.font_size * view.zoom))
            .desired_rows(1)
            .desired_width(width)
            .margin(Vec2::new(node.pad_x, node.pad_y) * view.zoom)
            .text_color(self.zen_colors().map_or_else(
                || color32(node.style.text_color),
                |_| ui.visuals().text_color(),
            ))
            .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
            .lock_focus(true);
        let place = Rect::from_min_size(rect.min, Vec2::new(width, rect.height()));
        let response = ui.put(place, editor);
        // 给读屏软件一个名称。
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_label("主题标题"));
        if edit.focus {
            response.request_focus();
            edit.focus = false;
        }
        edit.apply_caret(ui.ctx(), response.id);
        let lost = response.lost_focus();
        self.editing = Some(edit);

        if escape {
            self.cancel_edit();
        } else if tab {
            self.perform(Action::AddChild);
        } else if enter || lost {
            self.commit_edit();
        }
    }
}

fn hit_node(layout: &SheetLayout, view: View, center: Pos2, pos: Pos2) -> Option<usize> {
    let world = (pos - center - view.pan) / view.zoom;
    layout.nodes.iter().rposition(|node| {
        let r = node.rect;
        world.x >= r.x && world.x <= r.right() && world.y >= r.y && world.y <= r.bottom()
    })
}

fn world_at(center: Pos2, view: View, pos: Pos2) -> Vec2 {
    (pos - center - view.pan) / view.zoom
}

/// 被概要 `summary` 覆盖的普通子主题在布局里的下标，按文档顺序。
fn summary_child_nodes(
    doc: &mm_model::Document,
    layout: &SheetLayout,
    summary: mm_model::TopicKey,
) -> Option<Vec<usize>> {
    let (parent, _index, _, _) = doc.summary_range(summary).ok()?;
    let children = doc.topic(parent)?.children();
    children
        .iter()
        .map(|key| layout.nodes.iter().position(|node| node.topic == *key))
        .collect()
}

/// 一个主题连同它可见后代的并框：(min_x, min_y, max_x, max_y)。
fn subtree_bounds(layout: &SheetLayout, index: usize) -> (f32, f32, f32, f32) {
    let node = &layout.nodes[index];
    let mut bounds = (
        node.rect.x,
        node.rect.y,
        node.rect.x + node.rect.w,
        node.rect.y + node.rect.h,
    );
    for next in &layout.nodes[index + 1..] {
        if next.depth <= node.depth {
            break;
        }
        bounds.0 = bounds.0.min(next.rect.x);
        bounds.1 = bounds.1.min(next.rect.y);
        bounds.2 = bounds.2.max(next.rect.x + next.rect.w);
        bounds.3 = bounds.3.max(next.rect.y + next.rect.h);
    }
    bounds
}

/// 概要 `summary` 覆盖 `start..=end` 这些子主题时，画布上括号和手柄的几何。
/// 范围越界，或子主题不在布局里（比如父主题被折叠）时返回 `None`。
pub(crate) fn summary_geometry(
    doc: &mm_model::Document,
    layout: &SheetLayout,
    summary: mm_model::TopicKey,
    start: usize,
    end: usize,
) -> Option<SummaryGeometry> {
    let nodes = summary_child_nodes(doc, layout, summary)?;
    if start > end || end >= nodes.len() {
        return None;
    }
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &index in &nodes[start..=end] {
        let (x0, y0, x1, y1) = subtree_bounds(layout, index);
        min_x = min_x.min(x0);
        min_y = min_y.min(y0);
        max_x = max_x.max(x1);
        max_y = max_y.max(y1);
    }
    let side = layout.nodes[*nodes.get(start)?].side;
    let (vertical, bar, near) = match side {
        mm_layout::Side::Left => (true, min_x - 10.0, min_x),
        mm_layout::Side::Right => (true, max_x + 10.0, max_x),
        mm_layout::Side::Up => (false, min_y - 10.0, min_y),
        mm_layout::Side::Down => (false, max_y + 10.0, max_y),
        mm_layout::Side::Center => (true, max_x + 10.0, max_x),
    };
    let (low, high) = if vertical {
        (min_y, max_y)
    } else {
        (min_x, max_x)
    };
    Some(SummaryGeometry {
        start,
        end,
        vertical,
        bar,
        near,
        low,
        high,
    })
}

/// 指针在世界坐标 `world` 指向的第几个普通子主题：取分支盒中线离得最近的那个。
fn summary_child_at(
    doc: &mm_model::Document,
    layout: &SheetLayout,
    summary: mm_model::TopicKey,
    world: Vec2,
) -> Option<usize> {
    let nodes = summary_child_nodes(doc, layout, summary)?;
    let side = layout.nodes[*nodes.first()?].side;
    let vertical = matches!(
        side,
        mm_layout::Side::Left | mm_layout::Side::Right | mm_layout::Side::Center
    );
    let mut best: Option<(usize, f32)> = None;
    for (index, &node) in nodes.iter().enumerate() {
        let (x0, y0, x1, y1) = subtree_bounds(layout, node);
        let distance = if vertical {
            (world.y - (y0 + y1) / 2.0).abs()
        } else {
            (world.x - (x0 + x1) / 2.0).abs()
        };
        if best.is_none_or(|(_, nearest)| distance < nearest) {
            best = Some((index, distance));
        }
    }
    best.map(|(index, _)| index)
}

/// 拖着第 `dragged` 个主题、指针在 `pos` 时会落到哪里。落在自己或自己的子树上无效。
fn drop_target(
    layout: &SheetLayout,
    view: View,
    center: Pos2,
    pos: Pos2,
    dragged: usize,
) -> Option<Drop> {
    let target = hit_node(layout, view, center, pos)?;
    let mut ancestor = Some(target);
    while let Some(index) = ancestor {
        if index == dragged {
            return None;
        }
        ancestor = layout.nodes.get(index)?.parent;
    }
    let node = layout.nodes.get(target)?;
    if node.parent.is_none() {
        return Some(Drop::Child(target));
    }
    let world_y = (pos.y - center.y - view.pan.y) / view.zoom;
    let fraction = (world_y - node.rect.y) / node.rect.h.max(1.0);
    Some(if fraction < 0.25 {
        Drop::Before(target)
    } else if fraction > 0.75 {
        Drop::After(target)
    } else {
        Drop::Child(target)
    })
}

fn guide_lines(moving: Rect, targets: impl Iterator<Item = Rect>) -> Vec<[Pos2; 2]> {
    let mut best = [None; 2];
    let mut distance = [f32::INFINITY; 2];
    for t in targets {
        for (axis, pairs) in [
            [
                (moving.center().x, t.center().x),
                (moving.left(), t.left()),
                (moving.right(), t.right()),
            ],
            [
                (moving.center().y, t.center().y),
                (moving.top(), t.top()),
                (moving.bottom(), t.bottom()),
            ],
        ]
        .into_iter()
        .enumerate()
        {
            for (me, other) in pairs {
                let d = (me - other).abs();
                if d <= 4.0 && d < distance[axis] {
                    let span = moving.union(t);
                    distance[axis] = d;
                    best[axis] = Some(if axis == 0 {
                        [
                            Pos2::new(other, span.top()),
                            Pos2::new(other, span.bottom()),
                        ]
                    } else {
                        [
                            Pos2::new(span.left(), other),
                            Pos2::new(span.right(), other),
                        ]
                    });
                }
            }
        }
    }
    best.into_iter().flatten().collect()
}

#[cfg(test)]
mod guideline_tests {
    use super::*;

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect {
            min: Pos2 { x: x0, y: y0 },
            max: Pos2 { x: x1, y: y1 },
        }
    }

    #[test]
    fn no_targets_no_lines() {
        let m = rect(10.0, 10.0, 50.0, 50.0);
        let lines = guide_lines(m, std::iter::empty());
        assert!(lines.is_empty());
    }

    #[test]
    fn vertical_alignment() {
        let m = rect(100.0, 50.0, 140.0, 90.0);
        let t = rect(100.0, 200.0, 160.0, 240.0);
        let lines = guide_lines(m, [t].into_iter());
        assert_eq!(lines.len(), 1);
        assert!((lines[0][0].x - 100.0).abs() < 0.01);
    }

    #[test]
    fn horizontal_alignment() {
        let m = rect(50.0, 100.0, 90.0, 140.0);
        let t = rect(200.0, 100.0, 240.0, 160.0);
        let lines = guide_lines(m, [t].into_iter());
        assert_eq!(lines.len(), 1);
        assert!((lines[0][0].y - 100.0).abs() < 0.01);
    }

    #[test]
    fn both_axes_two_lines() {
        let m = rect(100.0, 100.0, 140.0, 140.0);
        let t = rect(100.0, 200.0, 160.0, 240.0);
        let other = rect(300.0, 103.0, 380.0, 175.0);
        let lines = guide_lines(m, [t, other].into_iter());
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn beyond_threshold_no_line() {
        let m = rect(100.0, 50.0, 140.0, 90.0);
        let t = rect(110.0, 200.0, 160.0, 240.0);
        let lines = guide_lines(m, [t].into_iter());
        assert!(lines.is_empty());
    }

    #[test]
    fn center_alignment() {
        let m = rect(100.0, 50.0, 140.0, 90.0);
        let t = rect(80.0, 200.0, 160.0, 240.0);
        let lines = guide_lines(m, [t].into_iter());
        assert_eq!(lines.len(), 1);
        assert!((lines[0][0].x - 120.0).abs() < 0.01);
    }
}

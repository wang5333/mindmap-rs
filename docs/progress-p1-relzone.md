# P1 攻坚工作日志：W8 关系线与专区（15 项）

工作树：`p1s7-relzone`，分支 `codex/mindmap-p1-relzone`。测试文件 `crates/session/tests/it/p1_relzone.rs`、`crates/desktop/tests/it/relzone.rs`；桌面 hook 模块 `crates/desktop/src/relzone_canvas.rs`。

## 批次一：引擎与布局闭环（#208/#209/#210/#213）+ 专区渲染层序（#202/#214-217）

### #209/#210 zone.fold / zone.unfold
- 改前问题：只写专区 folded 值，布局不消费，成员照常排版。
- 改后实现：`tidy::measure` 读取 `sheet.extra["zones"]` 的 folded 专区 items，
  命中成员整棵子树不排版不绘制（成员一藏其后代无法排版，未经原版确认），
  数量如实计入新增 `SheetLayout.zone_hidden`；根主题即使被 items 引用也绝不隐藏。
- 验证证据：`zone_fold_hides_members_from_layout_and_unfold_restores`（折叠后成员坐标
  不存在于 nodes/links、zone_hidden=3、展开恢复、undo/redo 逐步还原）；
  `zone_fold_only_members_hidden_and_root_never_hidden`（根不隐藏）；
  `zone_folded_hides_members_in_svg_but_zone_body_remains`（SVG 里成员消失而专区容器保留）；
  `zone_fold_readonly_rejected`（只读拒绝）。

### #208 zone.autoFit
- 改前问题：开关只触发一次适配。
- 改后实现：`Session::run_internal` 事务收尾钩 `zone::autofit_continuous_pass`——
  任何非几何类编辑命令成功后，autoFitContent=true 且未折叠的专区按成员（含可见子树）
  布局包围盒（padding 24，与 resizeToFit 一致）在本事务内重算几何；原子并入同事务，
  一次 undo 把成员修改与专区几何一并还原。显式几何命令（resize/create/createByDrag/
  resizeToFit/autoFit/duplicate/fromSelection）与 undo/redo 不触发（用户意图优先）。
- 验证证据：`zone_autofit_recomputes_after_member_geometry_changes`（加子主题后宽度真实增长、
  成员矩形全部落在专区之内、第二次编辑持续生效、undo 原子还原）；
  `zone_autofit_tracks_member_removal_and_disabled_zone_untouched`（删除成员后重算、
  autoFit=false 专区不受影响）；`zone_autofit_skips_folded_zones_and_explicit_resize`
  （折叠中不重算、显式 resize 不被覆盖但后续编辑恢复持续适配）。

### #213 zone.clearContent
- 语义核实结论：原版运行时 `editor.clearZonesContent` 无删除语义记录，
  docs/observed 未记录成员删除行为；结合 `zone.deleteOnly` 单独存在，
  清空 = 解除归属（成员移出专区），**不删除主题本身**；死引用随清空一并移除。
  现状实现已符合，本批次补证。
- 验证证据：`zone_clear_content_prunes_dead_items_and_is_atomic`（清空后 items 为空、
  主题仍在文档、一次 undo 原子恢复 items 含死引用原样、标题等字段不受影响）。

### #202/#214-217 专区渲染与层序
- 改前问题：专区无任何可视层，导出与桌面都不画。
- 改后实现：`mm_export::adorn` 新增 `ZoneDraw`/`compute_zones`：专区体按 position/size
  （布局坐标约定，未经原版确认、与导出裁切同一约定）、标题贴体上方 34 高
  （docs/observed/02 §6 实测）、样式读 style.properties（svg:fill/svg:opacity/line-*/
  与 style.zone.fill/border 命令写入一致）；`render_svg` 在主题节点之前按 zones 数组顺序
  （层序）画 `<rect class="zone-body">` 与标题元素；PNG 走同一 render_svg。
  数据不合法（缺 position/size、非正宽高）如实计入 `skipped_zones`。
- 验证证据：`zone_svg_renders_body_title_and_layer_order`（元素树存在、
  绘制顺序随 arrangeFront/Back/Forward/Backward 变化）；
  `zone_svg_uses_custom_fill_and_border_style`（style.zone 命令的颜色/透明度/虚线生效）；
  `zone_arrange_changes_raster_pixels_in_overlap`（**像素级遮挡证据**：红蓝不透明专区
  重叠区像素随 arrangeBack/Forward/Backward/Front 真实互换，蓝像素计数 减少/恢复 方向正确）。

### #194/#197/#198/#200/#203/#206 桌面接线（画布绘制 + 拖动 hook）
- 新增 `crates/desktop/src/relzone_canvas.rs`（独立模块，不改既有逻辑行）：
  - 几何层（与 mm_export::adorn 同规则，桌面不依赖 mm-export）：`sheet_relationships`
    （贝塞尔控制点：{x,y} 相对锚点/{angle,amount} 极坐标/默认三分点）、
    `sheet_zones`、`sheet_boundaries`（外扩 9+线宽、样式字段、标题位置与导出一致）；
  - 绘制层：`paint_underlay`（专区按层序+外框体，主题节点之前）、
    `paint_overlay`（关系线贝塞尔+控制点手柄+选中专区 8 手柄+外框手柄+拖拽预览，节点之后）；
  - 交互 hook（纯函数可单测）：`zone_hit_at`（重叠取最上层、标题框算命中）、
    `zone_handle_at/zone_resize_geometry`（8 手柄、锁比例、最小 8px）、
    `zone_drag_create_args/zone_drag_preview_rect`（4px 阈值）、`topics_in_rect`、
    `rel_control_handle_at/rel_drag_control_point_args`（指针→相对锚点偏移）、
    `boundary_handle_at/boundary_drag_index/boundary_resize_args`。
- canvas.rs 纯加法接线：拖动开始优先识别 relzone 手势（控制点>选中专区手柄>外框手柄>专区工具），
  松手统一走 `zone.createByDrag`/`zone.resize`/`rel.dragControlPoint`/`boundary.resize` 命令；
  点击未命中主题时按层序命中专区并选中；菜单「插入→专区（拖拽创建）」激活工具（Action::ZoneTool，
  已登记进窗口动作白名单测试）。
- #197 引擎侧补证：`rel_control_point_drag_roundtrip_and_validation`（往返、非法 point/越界坐标拒绝、
  controlPoints 未知形状拒绝且原样保留、undo 还原）。
- 验证证据：desktop `relzone` 集成测试 3 项（egui_kittest 真实驱动：
  拖拽创建专区含成员与原子 undo、点击本体命中选中、拖右下角手柄放大）；
  hook 单测 7 项（命中层序、resize 自由/锁比例几何、手柄位置、拖拽阈值、
  贝塞尔与控制点偏移换算、范围解析）。

## 坐标与语义约定（未经原版确认，集中说明）
1. 专区 position/size 按布局坐标系解读（导出裁切 zone_rect_in_layout 原为中心主题锚点偏移，
   本批次统一为布局坐标，两者在根节点位于原点近似一致；docs/observed/03 未逆向坐标原点）。
2. 折叠专区隐藏成员整棵子树；折叠的专区容器本身照常绘制。
3. autoFit 包围盒含成员可见子树；空成员专区不重算。
4. 关系线控制点 {x,y} 为相对端点锚点偏移（引擎参数 doc 原文），angle/amount 极坐标为推断规则。
5. 外框手柄在框上下边中央（左右生长结构），拖动映射最近的兄弟下标——推断，未经原版确认。

## 受限项（如实汇报）
- 桌面 GUI 帧级像素：egui_kittest 驱动到命令层与选中状态，帧内 painter 输出未做截图级像素断言；
  绘制正确性由 SVG/PNG 导出侧像素与元素树证据 + 几何层双端同规则测试覆盖。
- 关系线箭头/线型多样式（style.rel.arrows 等）是 P2 项，不在本批次；虚线线型桌面端按段绘制近似。
- zone.editTitle 等专区富文本样式渲染按纯文本标题处理（与导出一致）。

## 批次二：GUI 级拖动集成补证 + 持久化闭环

- `drag_relationship_control_point_updates_document`（#197 GUI 证据）：egui_kittest 真实拖拽
  控制点手柄，controlPoints["0"] 落库非零偏移、undo 后消失。
- `drag_boundary_edge_handle_resizes_range`（#200 GUI 证据）：拖外框终点手柄，
  boundary.resize 落库且范围合法（start<=end 不越界）。
- `zone_survives_save_and_reopen_with_all_fields`：专区全部字段（title/folded/items/
  position/style/opacity）经 file.saveAs 写入真实文件字节，重开原样可读且折叠继续隐藏成员
  （zone_hidden=1）。
- 验证：976 项测试全绿（session/layout/export/desktop），clippy -D warnings 零警告。

## 批次三：断言强化与预览证据

- `drag_creates_zone_with_members_inside_rect` 增强（#203 预览证据）：拖拽进行中文档零写入，
  松手才一次性创建（撤销粒度正确）；创建一次后工具自动解除，符合状态栏提示。
- `drag_boundary_edge_handle_resizes_range` 增强（#200）：落库终点与按指针位置换算的参考下标
  完全一致，且范围真实扩大（非恒等）。
- desktop 247 项测试全绿。

## 批次四：resize 实时预览证据

- `drag_zone_corner_handle_resizes` 增强（#206）：拖动中（未松手）文档尺寸保持 200 不变，
  实时预览只是画面层矩形；松手后一次性落库放大的宽高。
- 最终全量：976 项测试全绿（session 668+、desktop 247、layout/export 全数），
  clippy -D warnings 零警告。

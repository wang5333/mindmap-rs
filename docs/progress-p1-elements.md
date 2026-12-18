# P1 真实性开发进度记录 · W3 笔记与任务体系（elements 批次）

工作树 `p1s3-elements`，分支 `codex/mindmap-p1-elements`，基线 `6f341675`。
本文件记录 `docs/audit-543/remaining.tsv` 中 W3 负责的 11 项 P1 的真实改造、验证证据与 Git 提交号。
`docs/audit-543/` 原始审计快照保持不动；`docs/progress-p1.md` 由主协调代理统一记账，本文件是 W3 自己的工作日志。

## 环境说明（诚实记录）

- 按公共规则先使用共享编译缓存 `CARGO_TARGET_DIR=/Users/a33/.codex/worktrees/836f/code/mindmap-rs/target`。实测发现：多个工作树并行修改同一 crate（本批为 `mm-layout`，W2 布局批次也在改）时，cargo 的 fingerprint 以**包源路径**区分，但 `libmm_layout.rlib` 等顶层产物会被后编译者**原地覆盖**，导致「测试链接到的 layout 产物」与「本会话源码」不一致（表现为编译期 `no field note on Placed` 假错与测试名单闪烁）。这不是误判，是共享缓存无法承载并行改同一 crate 的固有限制。
- 为保证验证真实可信，本批起改用**本工作树私有 target**（`unset CARGO_TARGET_DIR`）。私有编译完整重建全部依赖，无网络下载。锁文件未动、`--locked` 始终生效。

---

## 第一批（commit 18e78a43）：#218 insert.note、#219 note.edit、#221 note.displayAll

### #218 insert.note 插入富文本笔记
- **改前问题**：`insert.note` 只写纯文本；富文本另有 `note.richText` 写 `ops` 增量，两个入口分裂（审计原文「插入入口写纯文本，另有富文本命令」「统一接入富文本编辑器」）。
- **改后实现**（`crates/session/src/commands/notes_ext.rs`）：
  - 新增 `html` 参数：白名单净化（inline 标签 b/strong/i/em/u/s/strike/del/code/a/br/span，块级 p/div/ul/ol/li/blockquote/pre/h1-h3；`script/style/iframe/object/embed/form` 连同内容剥掉；未知标签剥壳留内容；`<a>` 只保留 http/https href），输入上限 64KiB / 512 标签；
  - 净化后写入 `realHTML.content`，同步抽取 `plain.content`（块级边界转换行），无旧版 `ops` 时生成最小 ops 增量；已有 `ops`/`html`（旧版）副字段与未知键原样保留不覆写；
  - `html` 与 `text` 互斥校验；纯文本路径保持原有行为（已有富文本必须 discardFormatting 确认才拍扁）；
  - 注册表指向 `notes_ext::insert_note`，elements.rs 原实现保留为 `pub`（仅可见性变化，函数体未动）。
- **验证证据**：`p1_insert_note_rich_html_roundtrips_through_xmind_package` —— 真实 `file.saveAs` 写出 .xmind 包（deflate 压缩条目），测试内 zip/deflate 解码器读回 `content.json` 逐字段断言 `realHTML`/`plain`/`ops` 字节一致；`Session::open` 重开再断言一次；撤销后笔记消失、重做恢复。`p1_insert_note_html_preserves_existing_ops_and_unknown_keys` 断言既有 ops/旧版 html/未知键不被覆写。`p1_insert_note_rejects_bad_html_and_respects_discard_formatting` 断言超大输入、纯脚本输入、html+text 混用均被拒。

### #219 note.edit 编辑/删除/画布显示
- **改前问题**：能写 `notesDisplay` 字段，但笔记不会在画布上出现（审计「让笔记直接在画布显示」）。
- **改后实现**：
  - `note.edit` 支持 `html` 富文本编辑（与 insert 同一净化管线），undo 逐字节还原旧 realHTML；
  - `crates/layout`：`Placed` 新增 `note: Option<PlacedNote>` —— block 模式输出主题盒子下方的笔记卡片几何（折行、最多 6 行省略、宽 260pt 预算）与 `mm-note` 图标标记（icon 模式）；`marker_art` 新增 `mm-note`/`mm-task-cancelled` 画法；
  - `crates/export`：SVG 输出 `class="note-card"` 矩形与逐行 `class="note-text"` 文本、`class="note-icon"` 图标分组。位图/PDF 经由 SVG 栅格化自动继承。
- **验证证据**：`p1_note_block_layout_geometry_and_svg_export` —— 断言 `node1.note` 两行文本、卡片矩形在盒子下方、icon 主题无 note 几何但有 `mm-note` 标记、SVG 含 note-card/note-text/note-icon 元素与真实笔记文字。`p1_note_edit_html_display_and_undo_restores_exact_state` —— html 编辑、display 切换、删除三种操作的撤销/重做精确还原。

### #221 note.displayAll 批量显示
- **改前问题**：命令只写画布级 `topicNotesDisplay` 字段，不遍历主题（审计「遍历布局并显示全部笔记」）；且批量与单个显示状态不一致。
- **改后实现**（`notes_ext::notes_display_all`，注册表已改指向）：
  - 显式栈遍历画布主题树，为**每条有笔记的主题**写入/移除 `notesDisplay: "block"` 覆盖（无笔记主题不写）；
  - 画布总开关：开启写 `block`；关闭时值为 block 才删字段，文件里显式 `"icon"` 是用户选择、原样保留（此行为沿用既有测试 `sheet_switches_write_their_value_and_remove_it_when_off` 的预期，未改动预期）；
  - 批量操作在同一事务，一步撤销全部还原（含被覆盖主题此前的 `icon` 设置）。
- **验证证据**：`p1_note_display_all_sets_every_topic_and_undoes_in_one_step` —— 3 条笔记主题全部置 block、其中一条预设 icon 覆盖被批量改写、关闭后全部移除、两步撤销分别还原批量动作与单条 icon 覆盖。`p1_note_display_all_reports_consistent_counts` —— 无笔记主题不被写覆盖，返回 `shown` 计数与实际一致。

### 批次验证
- `cargo test -p mm-session --test it --locked`：**524/524 全部通过**（含全部既有测试无回归）；
- `cargo test -p mm-layout -p mm-export --locked`：26/26 通过；
- `cargo clippy -p mm-session -p mm-layout -p mm-export --all-targets --locked -- -D warnings`：0 错误；
- 修复过程中发现并遵守：共享 `sheet_fields` 既有测试对「显式 icon」的幂等预期**未改预期**，而是修正实现去满足它。

---

## 第二批（commit 见 git log）：#230 insert.task、#228 todo.cancel、#236 task.assignee、#237 task.dependency

### #230 insert.task 插入任务（完整任务面板）
- **改前问题**：只写 status/progress 两个字段（审计原文「只有状态与进度两个字段」「真实任务数据」）。
- **改后实现**（`commands/task.rs`）：start/due/duration 三缺互补推算（缺省时长 1 天）；priority 0–9、progress 百分比、creator、assignees（字符串或对象 `{name, role?, status?}`）完整面板参数；`start > due` 拒绝且原子回滚不留半次写入；`panel: true` 时返回子任务汇总进度 rollupProgress（直接子任务进度平均，docs §13.1「推断」如实标注）；日期互补算后的结果再校验一致性。
- **验证证据**：`p1_insert_task_full_panel_fields_and_rollup`（字段逐一断言、非法组合拒绝、rollup=0.75 精确匹配、撤销重做还原）；`p1_task_panel_roundtrips_through_xmind_package`（file.saveAs → Session::open 重开，status/start/due/duration/priority/progress/creator/assignees 八字段逐一往返）。

### #228 todo.cancel 取消待办（独立第三态）
- **改前问题**：cancel 只写字段不改进度与渲染（审计「贯穿进度计算与渲染」）。
- **改后实现**：highlight 筛选与布局高亮都把 cancelled 排除在 done/todo 之外（双过滤器不命中）；`mm-task-cancelled` 灰底白叉自定义标记画法；SVG 任务行 cancelled 时画删除线 `text-decoration="line-through"`；uncheck 从 cancelled 恢复 todo（progress 归零）。
- **验证证据**：`p1_todo_cancel_is_independent_third_state`（done 集合只含完成项、todo 不含取消项、all 三者全含；布局 task.status == cancelled；SVG 删除线断言；uncheck/undo 状态机还原）。
- **受限如实标注**：`status` 取值 "cancelled" 未经原版样本确认（corpus 无任务状态样本，docs §13.1「unconfirmed」），运行时照常记录。

### #236 task.assignee 负责人（协作状态记录）
- **改前问题**：只有字符串数组（审计「负责人的完整数据模型」「协作状态」）。
- **改后实现**：字符串与对象 `{name, role?, status?}` 形态共存；`status` 枚举校验（invited/accepted/declined/completed，本软件定义未经原版确认，如实标注）；`add` 搭配 `role`/`status` 创建对象条目；`setStatus`+`name` 邀请状态流转；非法状态拒绝；撤销还原。
- **验证证据**：`p1_task_assignee_object_form_with_invitation_status`（对象写入、状态流转、非法拒绝、undo 还原）；既有测试 `task_assignee_set_add_remove_and_undo` 无修改通过（字符串路径兼容）。

### #237 task.dependency 依赖关系
- **改前问题**：只在数组里追加记录（审计「真正建模」「循环检测」「排期变化」）。
- **改后实现**（`commands/task.rs` + 新模块 `commands/task_calc.rs`）：
  - **循环检测**：显式栈迭代遍历依赖图（无递归），直接环与跨分支环都拒绝，拒绝时原子回滚；自环沿用既有拒绝；
  - **双向索引**：返回值带 `predecessors`（本任务依赖谁）与 `successors`（谁依赖本任务）；
  - **排期联动**：Kahn 拓扑排序（迭代），FS 后续开始≥前置截止+1ms、SS≥前置开始、FF/SF 约束截止时间；重排保持时长不变；`task.dates` 改动同样触发联动，且整个联动在同一事务内——一步撤销全部还原；存量环数据跳过排期不报错（检测前写入的历史数据）。
- **验证证据**：`p1_task_dependency_cycle_detected_and_rejected_iteratively`（6 环链显式栈拒绝、错误信息含「循环」、原子性、跨分支环、双向索引断言）；`p1_task_dependency_fs_reschedules_successor_dates`（建链即重排、前置后移后续跟着移、撤销 task.dates 时后续日期一并还原）；`p1_task_dependency_ss_ff_sf_reschedule_rules`（SS/FF/SF 三种约束逐一断言）。

### 批次验证
- `cargo test -p mm-session --test it --locked`：**531/531** 通过；clippy 0 错误。

---

## 第三批（commit 见 git log）：#238/#239/#240/#241

### #238 task.displayInTopic 显示任务信息
- **改前问题**：只写自定义扩展字段（审计「真实的任务信息绘制」）。
- **改后实现**（新模块 `commands/task_ext.rs`）：写原版画布字段 `topicTasksDisplay`（关闭=none）并同步自定义扩展（兼容读）；布局层为带任务主题输出任务信息行（日期→进度→负责人→创建者）含真实几何，SVG 导出 `class="task-row"`。
- **验证证据**：`p1_task_display_in_topic_drives_layout_rows`（任务行含 01-05 日期、40% 进度、执行人名，几何非零；关闭后消失且原版字段为 none；撤销恢复）。

### #239 task.globalSettings 全局任务设置
- **改前问题**：写字段无实际效应（审计「全局设置真实的排期影响」）。
- **改后实现**：`skipNonWorkingDays` 写原版 `nonWorkingDaysSkipping: "skip"` 并真实进入排期引擎（task_calc::Calendar）；`hideCreator` 写原版 `topicTasksCreatorVisibility: "hidden"` 且布局任务行隐藏创建者；`calendar` 日历名记录。
- **验证证据**：`p1_task_global_settings_hide_creator_in_layout`（任务行创建者出现/消失与字段断言）；`p1_task_skip_non_working_days_reschedules_over_weekend`（周五截止后，周六/周日被跳过、后续顺推到周一 day 11；关闭跳过后新对任务紧贴周六开工 fri_end+1）。

### #240 task.workingDays 工作日历
- **改前问题**：数据结构但未接入排期（审计「真实排期计算」「规则验证」「ics」）。
- **改后实现**：
  - 周工作日 0–6 输入（0=周日转 ISO 7，兼容旧测试 `[7]` 拒绝语义）统一存 ISO 1–7；例外规则 `{date, working, repeat, interval?, rangeStart?, rangeEnd?}`，daily/weekly/monthly/yearly 重复真实参与 `is_working_day`（间隔、月度同日/同星期序、年度、生效区间全实现于 task_calc）；
  - **ICS 导入子集**：VEVENT 的 DTSTART;VALUE=DATE 与 RRULE FREQ/INTERVAL，折叠行处理，1MiB/2000 事件上限，非 ICS 文件与空文件明确拒绝；重复事件去重追加；
  - **ICS 导出**：非工作日例外写成合法 VCALENDAR（VERSION/PRODID/UID/DTSTART/SUMMARY/RRULE），写后真实读回验证；
  - 排期引擎实际效果：开启跳过时 start/due 落点自动对齐工作日、时长按工作日计。
- **验证证据**：`p1_task_working_days_exception_rules_affect_scheduling`（yearly 例外：1970-01-08 周四年度假期被跳过，后续顺推到周五）；`p1_task_working_days_import_export_ics`（导入 2 条、例外含 2026-05-01、导出读回含日期与 SUMMARY、损坏文件拒绝）；既有测试 `task_working_days_and_exceptions_validation` 无修改通过（0–6 编号、[7] 拒绝、hourly 拒绝语义全部保留）。

### #241 task.highlight 任务突出
- **改前问题**：只返回集合不渲染（审计「样式标记显示在导出里」）。
- **改后实现**：命令改为 `Effect::Edit`——匹配集合写入画布扩展 `org.xmind.ui.task.highlight`（`{filter, topics[]}`，随 .xmind 文件往返）；布局层据此输出 `highlighted`，导出层画 `class="task-highlight"` 琥珀色光圈（形状之下、不遮文字）；`clear` 参数清除标记；取消态第三态不命中 done/todo。
- **验证证据**：`p1_task_highlight_writes_marker_and_exports`（扩展写入、SVG 含 task-highlight、done/todo 切换集合变化、撤销还原上一集合）；既有测试 `task_highlight_filters_done_todo_and_all` 无修改通过。

### 批次验证
- `cargo test -p mm-session --test it --locked`：**537/537** 全部通过（含全部既有测试无回归）；
- `cargo clippy -p mm-session -p mm-layout -p mm-export --all-targets --locked -- -D warnings`：0 错误。

## 完善批（commit 101ad08e）：#228 取消标记渲染闭环

- **改后补充**：取消态任务在布局中注入 `mm-task-cancelled` 伪标记（灰底白叉，自创 id），出现在主题标记队列中并随 SVG 导出 `class="task-cancelled-icon"`，让「取消」不依赖任务行文本也直接可见；未取消主题不带该标记（隔离性断言）。
- **验证证据**：`p1_todo_cancel_is_independent_third_state` 增强断言（标记存在/隔离、SVG 画法 class、删除线文本装饰），最终全量 `cargo test -p mm-session --test it --locked` **537/537** 通过，layout+export 26/26，`cargo clippy --all-targets --locked -- -D warnings` 0 错误，`cargo fmt --all --check` 干净。
- **合规自查**：新增非测试代码零 unwrap/expect/panic/#[allow]；循环检测与排期拓扑均为显式栈/队列迭代；零新第三方依赖、Cargo.lock 未动；map_format.rs 仅 append-only 追加兼容包装函数。

## 设计决策与受限项汇总（如实汇报）

1. `task.highlight` 由 `Effect::Query` 改为 `Effect::Edit`：原实现只返回集合不产生任何效果，违反真实性原则；改为把匹配集合写入原版扩展 `org.xmind.ui.task.highlight`（docs §13 有出处），可撤销、随文件往返、驱动布局/导出。既有测试 `task_highlight_filters_done_todo_and_all` 断言的返回值形态保持兼容，无修改通过。
2. `status: "cancelled"` 字符串：corpus 无任何任务状态样本，docs §13.1 标注 unconfirmed；本实现沿用该值并在代码注释如实标注。
3. 排期对齐语义（落点顺推工作日 00:00、due 为最后计入工作日当日结束时刻、时长按天粒度）：docs 未定义，为本软件语义，代码注释如实标注「未经原版确认」。
4. 重排只向后推迟不向前收紧（约束满足时不动任务）——与常见项目管理软件一致；测试据此设计。
5. rollup 汇总进度为直接子任务进度平均（docs「推断」），仅 `panel: true` 时返回，不回写父任务字段。
6. 跨画布依赖：数据层允许写入（保留原样），排期联动仅在同画布内进行（布局器单画布架构决定），如实标注。
7. 工作日输入编号：沿用旧版自定义 0–6（0=周日）以保持既有测试语义，内部统一存 ISO 1–7 对齐原版 defaultWorkingDays。

## 完善批（commit 见 git log）：#240 ICS RRULE 高级参数 COUNT/UNTIL/EXDATE

- **改前问题**：ICS 导入只认 DTSTART 与 FREQ/INTERVAL，COUNT/UNTIL/EXDATE 未实现（第一批汇报如实标注的缺口）。
- **改后实现**：
  - `task_calc::CalendarRule` 增加 `count`/`until`/`exdates` 三字段，原版 `rules` 与旧版 `exceptions` 两条解析路径都填充；
  - 命中逻辑：`applies` 依次判生效区间 → UNTIL 终止（含当天）→ EXDATE 排除 → 锚定命中 → COUNT 次数上限；次数序号 `occurrence_index` 用显式迭代步进（上限 36600 次约百年日频）；
  - ICS 解析：`RRULE` 的 COUNT（1–10000 校验）/UNTIL（yyyymmdd→ISO）、`EXDATE` 独立属性行（逗号多值合并）；repeat=none 时高级字段清零避免误导；
  - ICS 导出：RRULE 序列化 COUNT/UNTIL，EXDATE 独立行逗号合并；手工例外参数校验非法 until/excludeDates/count=0 全部拒绝；
  - 排期触发闭环：`task.workingDays` 与 `task.globalSettings`（skip 开关）变更后立即沿依赖重排画布任务（同一事务原子可撤销）。
- **验证证据**：
  - `p1_ics_rrule_count_until_exdate_hit_logic` —— 真实命中验证：COUNT=3 的 day4/5/6 占用假期、day7 恢复（排期落点断言）；UNTIL 内 day25 周一假期生效落 day26、UNTIL 过期后 day32 周一恢复工作；EXDATE 排除 day18 周一假期落 day18，对照组（同规则无 EXDATE）落 day19，**差分对照证明排除语义真实生效**；
  - `p1_ics_export_serializes_count_until_exdate_roundtrip` —— 导出文件真实读回断言 COUNT=8/UNTIL=20261231/EXDATE 行与 20260508，完整导入往返后 count/until/excludeDates/repeat 四字段逐一保留。
- **批次验证**：`cargo test -p mm-session --test it --locked` **539/539** 全绿；clippy 0 错误；fmt 干净。
- **如实标注**：`step_forward` 对 Yearly 2 月 29 日锚定在平年回落到 2 月 28 日（本软件语义，docs 未定义）；`occurrence_index` 迭代步进上限 36600 次，超出范围的极端配置规则静默不命中（防御性上限，防畸形输入死循环）。

## 补证批（commit 见 git log）：任务画布设置的 .xmind 包往返证据

- **补证动机**：规格核心要求是「写字段必须随真实 .xmind 包往返」。前两批对任务面板字段（#230）与笔记（#218）已有包往返测试；本批补齐画布级设置的原版字段与扩展往返证据。
- **验证证据**：`p1_task_sheet_settings_roundtrip_through_xmind_package` —— `file.saveAs` 写出真实包 → `Session::open` 重开 → 逐一断言：`nonWorkingDaysSkipping="skip"`、`topicTasksCreatorVisibility="hidden"` 两个原版画布字段；`org.xmind.ui.task.calendar` 扩展的 name/例外 count/until；`org.xmind.ui.task.highlight` 扩展的 filter 与主题集合。
- **批次验证**：`cargo test -p mm-session --test it --locked` **540/540** 全绿；`cargo test --workspace --locked` 880/880 全绿（32 个测试二进制）；clippy 0 错误；fmt 干净。

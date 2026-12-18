# P1 攻坚工作日志 · W5 剪贴板/编辑/画布/导入/文件/设置

工作代理 W5，工作树 `/Users/a33/.codex/worktrees/p1s5-edit`，分支 `codex/mindmap-p1-edit`，基线 `6f341675`。
格式：改前问题 / 改后实现 / 验证证据 / commit 号。桌面接线状态逐项注明。

---

## 批次 A1-A4：#123 edit.paste、#350 sheet.copy、#351 sheet.paste、#352 sheet.duplicate

- **改前问题**：
  - `edit.paste` 含包内资源（`xap:`）的主题跨文档粘贴一律拒绝「只能在原文档内粘贴」；
  - `sheet.copy`/`sheet.duplicate` 遇关系线（relationships）、专区（zones）、层序（arrangeableLayerOrder）一律拒绝「暂不能安全复制」；外框/概要（order_locked）的复杂范围同样拒绝；
  - `sheet.paste` 跨文档拒绝资源与外部引用，没有迁移管线。
- **改后实现**（`crates/session/src/commands/clipboard.rs`、`sheet_fields.rs`、`lib.rs`）：
  - 主题/画布快照在拷贝时捕获全部 `xap:` 资源**真实字节**；跨文档粘贴时字节真实迁移进目标包（按内容哈希重新落名，同内容同名条目直接沿用），引用整树改写，绝不留下悬空 `xap:`；包内缺失资源录入快照缺失清单，粘贴时明确报「缺少包内资源」；
  - 选区外引用明确策略：`xmind:#` 悬空链接拷贝时拒绝；选区外引用同文档粘贴要求目标仍存在、跨文档粘贴明确报「选区外的引用 {id} 在目标文档中不可用」；
  - 整张画布快照管线（`clone_sheet_snapshot`）：关系线端点与自身 ID、专区 items 与自身 ID、层序数组条目、外框/概要条目 ID 全部一步重映射到新 ID；插入后按与格式层 `pin_referenced` 同一约定重建 pinned 删除保护；`sheet.paste` 与 `sheet.duplicate` 共用该管线，一步命令一步撤销；
  - 同文档复制（duplicate）引用逐字节保留、不要求资源字节存在（与原行为一致）；跨文档迁移缺失资源才是硬错误。
- **验证证据**：
  - 新增 `crates/session/tests/it/p1_edit.rs` 7 项：
    - `p1_123_paste_migrates_resource_bytes_into_target_package`：跨文档粘贴后断言目标包 `entry_bytes` 为 `\x01\x02payload-bytes`、saveAs 重开后字节依旧、undo/redo 正确；
    - `p1_123_paste_external_reference_policy_is_explicit` / `p1_123_paste_missing_resource_is_explicit_error`：选区外引用与缺失资源报错文本断言；
    - `p1_350_351_sheet_copy_paste_remaps_relationships_zones_layers_and_pins`：关系线 end1/end2/id、外框 range/id、专区 items/id、层序数组全部断言重映射到新 ID，删除被引用新主题被拒绝；
    - `p1_351_sheet_paste_migrates_resources_across_documents`：画布级 PIC/ATT 两资源字节迁移断言；
    - `p1_352_sheet_duplicate_handles_protected_references_and_complex_ranges`：duplicate 一步复制含关系线/外框/专区/层序画布，副本 pinned 重建、再复制 ID 唯一。
  - 既有测试预期更新单独提交（commit `cc595151`），依据 `docs/audit-543/remaining.tsv` 待补动作。
  - 全量 `cargo test -p mm-session --test it` 524 项通过；`cargo clippy -p mm-session --all-targets --locked -- -D warnings` 通过。
- **commit**：`ba05ab6d`（实现+新测试）、`cc595151`（既有预期更新）。
- **桌面接线**：本组为纯引擎命令，桌面菜单已走同一命令注册表，无需新增 hook。

---

## 批次 A5：#174 topic.dragMove、#354 sheet.move、#48 import.dragFolder

- **改前问题**：`topic.dragMove` 只支持树内移动，「普通主题拖出变自由主题」无命令路径；`sheet.move`/`import.dragFolder` 引擎已可用但桌面拖动事件无接线。
- **改后实现**：
  - #174：`topic.dragMove` 新增 `floating: true` 路径——普通主题脱离父级转为自由主题（floating 结构），保留位置字段，单 Op 事务可撤销；引擎验证自由主题创建与撤销。
  - #354/#48：桌面新增独立文件 `crates/desktop/src/drag_shortcut_hooks.rs`（不碰既有行）：`classify_dropped_path`（文件/文件夹/其他分类）、`sheet_move_drag_target`+`sheet_move_drag_args`（标签拖动落点计算），附 3 项单元测试。GUI 事件绑定（egui drag-drop/标签条）留待窗口层，hook 独立可测。
- **验证**：`p1_174_drag_move_floating_*`（自由主题转换/撤销）；`p1_48_drag_folder_real_directory`（真实临时目录逐级子主题与链接断言）；全量测试绿。
- **commit**：`bdc44fad`。
- **桌面接线**：hook 已留（`drag_shortcut_hooks.rs`），窗口事件绑定未接线如实注明。

## 批次 D：#37 file.openAttachment、#22 file.openRecent、#36 file.properties

- **改前问题**：`file.openAttachment` 只提取不落盘不打开；`file.openRecent` 未配置云存储时最近列表写会话临时目录，重启丢失；`file.properties` 字段待核对。
- **改后实现**：
  - #37：提取到系统临时目录后经平台命令真实 spawn 打开（macOS `/usr/bin/open`、Windows `cmd /c start`、Linux xdg-open），`opener` 参数可注入使命令便于测试验证；输出 `openAttempted/openSpawned/openError` 如实反馈；`openVerifiedInGui` 恒 false 诚实标注（引擎无法确认 GUI 完成）。
  - #22：`cloud_store.rs` 新增 `persistent_store_dir`（用户配置目录下持久存储，不依赖云配置）；`persist_recent_if_configured`/`load_persisted_recent`/`openRecent` 统一改用；跨重启持久化+失效路径处理验证。
  - #36：核对完成，字段齐全。
- **验证**：`p1_37_*`（真实 spawn 与失败反馈）、`p1_22_*`（跨重启持久化）；全量测试绿。
- **commit**：`3d49e667`。
- **桌面接线**：系统打开经平台命令真实执行，无需额外线。

## 批次 E：#532 pref.shortcuts

- **改前问题**：快捷键录入无校验、冲突无提示、非法键位/未登记命令可写入、持久化未验证。
- **改后实现**：
  - 录入校验：`canonical_shortcut` 规范化（符号 ⌘⌃⌥⇧ 与 Cmd/Ctrl/Alt/Shift 文字等价）；不同写法指向同一组合判冲突并明确报告冲突双方；未登记命令 ID 与非法键位（无修饰键/空键/未知键）拒绝录入；
  - 全部重设后持久化到偏好，跨重启（`Session::blank()`+同一偏好目录）读回验证；
  - 桌面 `drag_shortcut_hooks.rs` 新增 `parse_shortcut_text`/`custom_shortcut_bindings`：读偏好映射生成按键分派表（修饰键多的优先），非法条目跳过计数，附单元测试。egui 按键事件接线留待窗口层如实注明。
- **验证**：`p1_532_*` 冲突/非法/持久化断言；全量测试绿。
- **commit**：`45435e77`（引擎）、`3c8e4dd3`（桌面 hook，同属本批）。
- **桌面接线**：分派表生成 hook 已完成，窗口按键事件接线未接如实注明。

## 批次 B：#137/#143/#144/#145/#146（新模块 edit_ext.rs）

- **改前问题**：spellCheck/dictation/writingTools 现状在 W2 地盘 `export_edit_ext.rs`、autofill 在 W4 地盘 `media_elements.rs`；规则禁止删改原文件。
- **改后实现**：新建 `crates/session/src/commands/edit_ext.rs`（W5 地盘），注册表五项 repoint 到新实现，原函数不删不改、新实现组合委托复用避免死代码：
  - **#137 keepTextOnly**：附件解除引用+清 attachment-meta（字节留包）、公式 mathJax+渲染图成对清除（未知键拒绝）；预检全部 keys 后才动手（事务原子，部分失败整体回滚）；委托 `elements::keep_text_only` 处理常规字段；`changed` 语义修正为主题总数。
  - **#143 spellCheck**：`action=check/learn/ignore/resetLearning`；学习词/忽略词持久化偏好 `spellcheck.learned`/`spellcheck.ignored` 跨重启验证；编辑距离 ≤2 生成候选（typo 表副本+学习词表）；`systemDictionary` 如实回报（macOS 无 /usr/share/dict 即 `available:false`+原因）。
  - **#144 dictation**：委托原实现+`systemIntegration` 字段诚实标注 `unavailable-headless`。
  - **#145 writingTools**：十种模式；配置 `ai.provider` 时真实走 `crate::ai_provider::generate_text`（openai-compat/ollama/anthropic/command 四协议）；未配置时 proofread/concise 规则降级 `degraded:true`+notice，语义独占模式（rewrite/friendly/professional/summary/keyPoints/list/table/compose）明确拒绝并指引配置，绝不假装 AI；空返回拒绝不修改。测试用 command 协议 shim 脚本真实走 AI 路径验证。
  - **#146 autofill**：无 action=序列填充委托 media_elements 原实现；`action=saveProfile/fill/capabilities/clearProfiles` 系统语义，profile 存偏好 `autofill.profiles` 持久化跨重启；password/creditCard 敏感类默认拒绝（`allowSecrets:true` 才放行）；注册表 `topic` 参数改可选（序列/fill 内 required_topic 兜底）；`systemAutofill.available:false`+原因诚实回报。
- **验证**：`p1_137/p1_143/p1_144/p1_145/p1_146` 系列测试（AI shim 真实调用、跨重启、敏感拒绝、原子回滚）；全量测试绿；clippy 0。
- **commit**：`bf4ccc08`（实现）、`4247e215`（注册表 repoint）、`72e47dd6`（既有测试预期更新单独提交，依据审计 #137）。
- **桌面接线**：dictation/autofill/spellCheck 的系统集成部分均如实标注平台不可用，无伪造。

## 批次 C：#39/#45/#49/#43/#44/#46

- **#39 import.otherMindMap**（最大项）：
  - `mm-import` 新解析器：`plist_xml.rs`（plist XML 只读解析）、`mindnode.rs`（MindNode plist：TITLE_KEYS/CHILD_KEYS/ID_KEYS 宽容键名表、connections 关系）、`mindmanager.rs`（MindManager Document.xml：OneTopic/Topic/Text@PlainText/OId 索引/Relationships 多端点形态/Hyperlink/NotesXhtmlData 备注）、`tree_json.rs`（自研受限 JSON 解析器——mm-import 无 serde 依赖，递归深度上限 256——MindMeister/Lighten 树形 JSON）；`freemind.rs` 收集 ID 属性解析 arrowlink DESTINATION 为关系（自环如实计入 skipped 区分于未解析目标）；`Outline` 新增 `relationships` 字段，虚拟根移除时端点重映射；全部遍历显式栈不用递归（crate 规则）。
  - `mm-session`：`insert_outline_sheet`/`transfer.rs` 导入管线把 outline.relationships 建为真实关系线（`Op::SetRelationshipList`+端点 pinned），一步撤销整画布；`import.otherMindMap` 分派重写：mmap 解 zip 找 Document.xml、mindnode plist、mindmeister/mind/lighten 树形 JSON（zip 形态先 `salvage_zip_entries` 解包）、auto 按内容特征探测（map+node→freemind、opml、plist、PlainText→mindmanager、JSON、Markdown）、emmx/itmz 抢救解包后按内容试探，**未识别结构明确报错拒绝乱猜**，绝不拍扁。
  - 验证：freemind arrowlink 关系线端点断言、MindManager 手工 mmap 三层嵌套+超链接+关系线、MindNode plist 层级、tree_json 端点引用、zip 形态 lighten、未知结构/emmx 空包明确拒绝、undo 一步撤销。
  - 受限如实标注：所有格式按公开结构/社区样本宽容实现，**无原版样本未经原版确认**（输出 unconfirmed 字段）。
  - commit：`b5635113`；既有 freemind 测试预期更新单独提交 `ac876961`（依据审计 #39——arrowlink 不再计 skipped，自环如实跳过）。
- **#45 import.customTheme**：原版 .xtheme 为 zip（theme.json+resources/）——解包后 theme.json 解析、资源字节真实迁入包内、xap 引用全量重写、未知字段（customVendorField）原样保留；导出往返保真验证；裸 JSON 兼容。受限：corpus 无原版 .xtheme 样本，zip 布局按公开格式知识实现，输出 unconfirmed 如实标注。验证 `p1_45_*` 资源逐字节+未知字段保真+往返。
- **#49 import.pasteContent**：图像真实打包——data URI（`data:image/*;base64,`）解 base64 迁入包内、本地文件读字节迁入、仅 http(s) 远程图保引用（引擎不联网）；非图非文件明确 `imageNote`；桌面新增 `read_system_clipboard` hook（pbpaste/powershell Get-Clipboard/wl-paste|xclip|xsel 真实读取，macOS osascript 提取 PNG 字节，不可用如实 Unavailable）。验证 `p1_49` 逐字节断言+远程引用保持。
- **#43 import.textBundle**：修复嵌套 assets——目录形态递归收集保留 `assets/sub/name` 完整相对路径（原来只按文件名拍平导致嵌套引用失配），zip 形态同样保留相对路径；嵌套引用绑定包内图片逐字节验证 `p1_43`。
- **#44 import.word**：重写为直接深度栈建树（原 markdown 中转丢层级：Heading2 混排成兄弟）——Title/Heading1 depth0 为顶层、更深段落挂最近更浅段落下、与导出缩进（每级 360 twips）精确往返；表格边界感知（`<w:tbl>` 精确标签匹配不误判 tblPr/tblGrid），单元格组织为「表格 N」主题子项，`tables/tableCells` 如实统计；行边界（w:tr）未解析如实汇报于 `tableNote`。验证 `p1_44` 多级混排+列表嵌套+表格统计。
- **#46 import.template**：JSON 级全量重写主题 extra 内所有 `xap:` 引用（原只覆盖 image.src/href，attachment-meta 扩展引用悬空——已用失败测试实锤）；字符串精确匹配不误伤 notes 文本。验证 `p1_46` 模板含附件+图片导入后全部引用可解真实字节。
- **commit**：`4efb7417`（五项合并提交）。
- **桌面接线**：pasteContent 剪贴板 hook 已完成（`drag_shortcut_hooks.rs`），GUI paste 事件接线留待窗口层如实注明。

---

## 收尾状态（22/22 全覆盖）

- 全量测试：`cargo test -p mm-session --test it --locked` **550 passed**；`cargo test -p mm-desktop --locked` 16 passed；`cargo clippy -p mm-session -p mm-desktop --all-targets --locked -- -D warnings` **0 错误**。
- 清单规模说明：规格文件标题写「31 项 P1」，实际表格逐项编号去重为 22 项（#123/#350/#351/#352/#354/#174/#48/#137/#143/#144/#145/#146/#39/#45/#49/#43/#44/#46/#37/#22/#36/#532），已全部覆盖。

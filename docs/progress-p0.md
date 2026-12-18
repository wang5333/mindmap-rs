# P0 问题修复与真实进展记录

本文件在保留 [docs/audit-543](audit-543/README.md) 原始审计快照（基线 `bfc594af` / 审计 `06f9d6b0`）的前提下，逐项记录 35 项 P0 问题的真实修复进度、验证证据、残余差距与提交号。

> 口径约定：只有验证了实际行为与最终产物并通过 `cargo xtask gate` 的条目才登记为已完成；未完成部分如实列出。

## 已完成项

### 1. #479 `ai.agent.review` — 智能体事务隔离与安全审阅撤回
- **改前问题**：`ai.agent.review` 的 `revert` 直接调用通用 `session.undo()`，没有任何 AI 编辑时也会误撤人工新增的画布或人工编辑；缺少事务标识、预览与版本冲突检测。
- **改后实现**：
  - 在 `crates/session/src/history.rs` 引入事务来源（`TxnOrigin::User` / `TxnOrigin::Ai`）、审阅状态（`ReviewStatus::Pending` / `Accepted`）、基准版本号（`base_state`）和唯一事务标识（`ai-txn-<serial>`）。
  - 所有 `ai.*` 编辑命令以及通过 `Session::run_as_agent`（MCP `Host` 与桌面窗口桥接 `run_for_agent`）执行的编辑命令统一记为 `TxnOrigin::Ai`，普通用户操作记为 `TxnOrigin::User`。
  - `ai.agent.review` 新增 `preview` 动作，支持按 `txnId` 与 `expectedState` 预览、确认（`accept`）、安全撤回（`revert`）与反馈（`feedback`）。
  - 仅有人工修改、目标 AI 事务之后存在后续人工修改、已确认未指定 `txnId`、切换新文档标签页或版本不匹配时，明确返回 `conflict` 错误，文档、历史与脏状态保持不变。
- **验证证据**：
  - 单元测试/集成测试：`crates/session/tests/it/ai_ops_ext.rs` 中 `ai_agent_review_protects_manual_edits_and_tracks_transactions`（覆盖 7 组场景）与原有测试全部通过。
  - CLI 实测：`mm run -c 'sheet.add {"title":"人工新增"}' -c 'ai.agent.review {"action":"revert"}' -c 'doc.stats'` 正确返回 `code: "conflict"` 且拒绝误撤人工画布。
  - 全量门禁：`cargo xtask gate` 通过。
- **提交号**：`3942504c`
- **残余未完成部分**：桌面端交互式差异预览弹窗与提案级批量确认流程待后续 AI 面板迭代补齐。

### 2. #251 `insert.attachment`、#266 `insert.localImage`、#47 `import.dragFile` — 附件与本地图片真实打包入 `.xmind` 并跨机读回
- **改前问题**：
  - `insert.attachment` 只生成虚拟 `xap:resources/...` 路径，保存后的 `.xmind` 压缩包内没有真实附件字节；
  - `insert.localImage`（及 `image.change`）只写本机 `file://` URI，包内无图片资源，跨机后失效；
  - `import.dragFile` 仅写入链接和元数据，桌面端拖入非 `.xmind` 文件仍按打开导图处理，未接入拖放附件/文件夹逻辑。
- **改后实现**：
  - `crates/format-xmind/src/package.rs` 增加 `staged` 资源暂存机制、`stage_resource`（SHA-256 前缀 + 安全文件名）、`stage_entry`、`entry_bytes` 优先读取暂存资源，以及 `Package::write` 写出新增资源并同步更新 `manifest.json` 的 `file-entries`。
  - `insert.attachment` 真实读取本地文件（64 MiB 上限）或内联文本字节，入包并生成 `xap:resources/...` 与完整附件扩展；
  - `insert.localImage` 与 `image.change` 真实读取本地图片字节入包、自动解析 PNG/GIF/JPEG 真实像素宽高，写入 `xap:resources/...`；
  - `import.dragFile` 在 `mode: "attachment"` 且本地文件存在时真实读取字节入包并写入附件扩展；
  - `crates/desktop/src/lib.rs` 接通窗口 `dropped_files`：`.xmind` 打开导图，目录走 `import.dragFolder`，普通文件走 `import.dragFile`（`mode: "attachment"`）真实入包；
  - 同步加固 `insert.audioNote`：传入本地音频文件路径时同样真实入包。
- **验证证据**：
  - 集成测试：`crates/session/tests/it/media_elements.rs` 新增 `embedded_attachment_local_image_and_drag_file_survive_save_reopen_after_source_removed`——插入真实二进制附件、内联文本附件、真实可解码 PNG 图片与拖拽附件 → `file.saveAs` → **删除所有原本地文件** → `Session::open` 重开 → 验证 `manifest.json` 登记、`export.saveAttachment` / `export.saveTopicImage` 逐字节完全一致、`image.preview` 成功输出 `data:image/png;base64,...`，以及已有包二次追加保存不丢旧资源。
  - 全量门禁：`cargo xtask gate` 通过。
- **提交号**：`0554722c`
- **残余未完成部分**：尚未实现保存时自动回收已取消引用的孤立资源垃圾清理（不影响数据安全，现有行为与原样保留原则一致）。

### 3. #88 `print.split`（连带接通 #86 `print.pageSize`、#87 `print.scale`、#90 `print.monochrome`）— 真实多页切片 PDF 输出
- **改前问题**：`print.split` 仅在返回 JSON 里虚报 `pagesPerCopy`，实际输出 PDF 仍为单画布单页（单画布 2×3 返回 6 页实得 1 页、两画布 2×2 返回 8 页实得 2 页）；纸张尺寸、方向、页边距、缩放与黑白模式均未影响 PDF 字节。
- **改后实现**：
  - `crates/export/src/pdf.rs` 新增 `PrintPageOptions` 与 `render_print_pages`：支持 A3/A4/A5/Letter/Legal/Tabloid/B5 纸张点尺寸、横/纵向、四档页边距、fit/actual/custom 缩放、ITU-R BT.601 灰阶转换以及 `columns × rows` 真实像素分块切页。
  - `crates/session/src/commands/print_ext.rs` 中 `print.map` 与 `print.branch` 均改走 `render_print_pages`，将每张画布/分支真实切分为对应页数写入 PDF 页树。
- **验证证据**：
  - 集成测试：`crates/session/tests/it/print_ext.rs` 新增 `print_split_page_size_and_monochrome_produce_real_multipage_pdf`——验证默认 A4 横向 `/Count 1` 与 `/MediaBox [0 0 842 595]`；单画布 2×3 + A3 纵向 + 黑白打印产出 `/Count 6`、6 个 `/Type /Page` 对象、`/MediaBox [0 0 842 1191]`，且直接提取嵌入 JPEG 解码校验全图灰阶无彩色偏移；两画布 2×2 `scope=all` 产出 `/Count 8` 与 8 个 `/Type /Page` 对象。
  - 全量门禁：`cargo xtask gate` 通过。
- **残余未完成部分**：物理打印机系统队列提交（`print.printer` 枚举系统设备与提交打印作业）待后续 OS 打印后端补齐。


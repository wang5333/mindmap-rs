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
- **提交号**：`abbd0984`
- **残余未完成部分**：物理打印机系统队列提交（`print.printer` 枚举系统设备与提交打印作业）待后续 OS 打印后端补齐。

### 4. #29 `file.setPassword`、#30 `file.openEncrypted` — 兼容原版 Xmind 27.01 的真实文件加密与解密
- **改前问题**：设密仅在 `content.json` 中写入一段哈希元数据，落盘后 `content.json` 与附件均为明文，普通路径可直接读取大纲；`file.openEncrypted` 无法解密真实加密包。
- **改后实现**：
  - `crates/format-xmind/src/crypto.rs` 纯 Rust 实现标准 FIPS-197 AES-128/192/256-CBC + PKCS#7 填充、RFC-2104 HMAC-SHA512、RFC-2898 PBKDF2-HMAC-SHA512 与 Base64，零 `unsafe`，自带 NIST FIPS-197 与 RFC-4231 标准测试向量单测。
  - 严格遵循 `docs/format/01-文件包.md` 第 6 节原版加密规范：每条目（`content.json`、`metadata.json` 及全部 `resources/...`）使用独立随机 8 字节 salt + 16 字节 iv、1024 轮 `PBKDF2WithHmacSHA512` 派生 128 位密钥执行 `AES/CBC/PKCS5Padding` 加密，`manifest.json` 登记 `encryption-data` 与顶层 `password-hint`，并跳过旧明文缩略图以防内容泄露。
  - `Package::open` 遇到加密包返回只读且不解析明文文档；`Package::open_with_password` / `Session::open_with_password` 执行真实解密并校验填充与 JSON 有效性；`Session::save_to` 与撤销/重做联动，在加密状态落盘时自动走真加密并做带口令读回校验，移除密码后再保存恢复明文包。
- **验证证据**：
  - 密码学单测：`crates/format-xmind/src/crypto.rs` 中 `fips_197_aes_128_and_256_vectors` 与 `rfc_4231_hmac_sha512_and_entry_roundtrip` 通过。
  - 集成测试：`crates/session/tests/it/file_ops.rs` 新增 `encrypted_package_hides_plaintext_and_encrypts_attachments_until_unlocked`——验证设密保存后普通 `Session::open` 只读且 `doc.outline` 失败；直接读 ZIP 内 `content.json` 和附件均无明文；`manifest.json` 包含原版规范字段；错误口令拒绝、正确口令完整解密正文和附件；移除密码重存后恢复明文且附件无损。
  - 全量门禁：`cargo xtask gate` 通过。
- **提交号**：`6a42abc8`
- **残余未完成部分**：旧版 XML 一代 PKCS12 密钥派生分支（原版旧格式）与真机 Xmind 27.01 双向打开加密样本互测待真机验证。

### 5. #463 `gantt.exportImage`（连带升级 #93 `print.gantt`）— 真实日期时间轴甘特图渲染与 SVG/PNG/JPEG 导出
- **改前问题**：`gantt.exportImage` 导出 PNG 和 JPEG 时直接调用普通导图栅格化（字节完全等于普通导图）；SVG 也仅画固定进度条，没有真实起止日期、时间轴刻度、汇总条与依赖连线。
- **改后实现**：
  - `crates/export/src/gantt.rs` 实现完整甘特图时间轴渲染器 `render_gantt_svg`：读取每个任务的真实 `start`/`due`/`duration`、`progress`、`status`、`summary`、`assignees`、`dependencies`（FS/SS/FF/SF），通过精确民用日历算法生成日期刻度与网格，绘制左侧任务表列、按日期坐标映射的任务条与进度条、汇总任务横梁以及任务依赖折线箭头。
  - `crates/export/src/raster.rs` 新增公开 `svg_to_raster`（支持 PNG 与白底 JPEG 栅格化）。
  - `gantt.exportImage` 统一先生成真实甘特时间轴 SVG，再按格式输出 SVG 或经 `svg_to_raster` 栅格化为真正的甘特图 PNG/JPEG；`print.gantt` 亦复用同一时间轴甘特图渲染器生成 PDF。
- **验证证据**：
  - 集成测试：`crates/session/tests/it/tools_ext.rs` 新增 `gantt_export_image_renders_real_timeline_distinct_from_mindmap`——验证真实日期刻度（`05-01`、`05/01-05/04`）、进度（`50%`）、依赖连线与汇总角标；验证导出的甘特图 PNG 和 JPEG 均合法可解码、尺寸与返回值一致，且逐字节不等于同文档普通导图的 PNG 和 JPEG。
  - 全量门禁：`cargo xtask gate` 通过。
- **提交号**：`c3926dad`
- **残余未完成部分**：甘特图多页自动切片打印（与 `print.split` 联动分页）待后续补齐。

### 6. #468 `tools.mergeFiles`、#470 `tools.dataMasking` — 合并文件全要素保真与独立深度脱敏输出
- **改前问题**：
  - `tools.mergeFiles` 仅拷贝标题树，丢失主题样式、结构、笔记、标签、包内图片/附件字节与关系线，目录画布无跳转链接。
  - `tools.dataMasking` 仅在同文件内增加副本画布且只脱敏标题，未脱敏原画布仍在文件里，笔记、标签、附件名、任务负责人与关系线标题均残留原文。
- **改后实现**：
  - `tools.mergeFiles` 引入显式栈非递归 `clone_subtree_rich`：完整保留样式、折叠、结构、笔记、标签、标记与扩展，将源包中 `xap:resources/...` 真实字节迁移入目标包并更新引用，重映射子树内部主题链接与任务依赖，保留画布样式和映射后的关系线（`relationships`），并为 `createToc: true` 目录项写入 `xmind:#<根主题ID>` 真实跳转链接。
  - `tools.dataMasking` 实现全字段深度脱敏（标题、笔记并清除富文本副字段 `realHTML`/`ops`、标签、外链、剥离敏感附件与路径元数据、任务负责人、隐藏评论、关系线标题）；新增可选 `path` / `overwrite` 参数，可直接导出不含未脱敏原画布与敏感附件字节的独立脱敏 `.xmind` 文件。
- **验证证据**：
  - 集成测试：`crates/session/tests/it/tools_ext.rs` 新增 `merge_files_preserves_styles_resources_relationships_and_toc_links`（验证合并后删源文件重开、目录 `xmind:#` 跳转、主题填充色、关系线两端重映射及附件/图片逐字节导出）与 `data_masking_outputs_independent_file_without_original_sheet_notes_or_attachments`（验证独立脱敏包仅含 1 张画布、无 `resources/` 附件、整份 `content.json` 零敏感原文泄露）。
  - 全量门禁：`cargo xtask gate` 通过。
- **提交号**：`dbae416f`
- **残余未完成部分**：脱敏规则当前覆盖邮箱、连续数字、负责人及 strict 全文打码，自定义正则规则词典待后续扩展。

### 7. #28 `file.fileCache`、#34 `file.repairOpen`、#38 `file.securityPrompt` — 持久化崩溃恢复、受损包结构与资源抢救、打开外部资源强制安全拦截
- **改前问题**：
  - `file.fileCache` 仅存于进程内存，崩溃或重启后全部丢失；
  - `file.repairOpen` 仅提取扁平标题行，丢失多级树结构、笔记和包内完好资源，也没有损失清单；
  - `file.securityPrompt` 未接入 `link.open` 和 `file.openAttachment`，打开高危脚本或未信任外链时毫无拦截。
- **改后实现**：
  - `file.fileCache` 支持 `cacheDir` 磁盘持久化（原子写出 `<id>.xmind` 与 `index.json`，保留最近 30 份自动清理），新增 `autoBackup`（无未保存改动自动跳过），支持跨进程重启后的 `list`、`restore`（从磁盘完整恢复）与 `clear`。
  - `crates/format-xmind/src/package.rs` 新增 `salvage_zip_entries` 逐条抢救受损 ZIP 可读条目；`file.repairOpen` 按显式栈重建多画布与多级主题树、恢复笔记/样式与完好 `resources/...` 资源、自动重分配重复/缺失 ID、过滤断链关系线与丢失资源引用，并输出详尽 `repairActions` 与 `losses` 清单。
  - `file.securityPrompt` 抽取出统一 `evaluate_security_target`（含可执行扩展名与 `javascript:`/`data:` 等危险协议），强制接入 `link.open` 和 `file.openAttachment`：高危目标未确认直接拦截拒绝，中危外链未信任返回 `opened: false, blockedBySecurity: true, requiresPrompt: true`，支持 `confirmed: true` 与白名单放行。
- **验证证据**：
  - 集成测试：`crates/session/tests/it/file_ops.rs` 新增 3 个端到端测试：`file_cache_persists_to_disk_and_recovers_after_crash_restart`、`repair_open_recovers_hierarchy_resources_and_reports_losses`、`security_prompt_enforced_before_opening_external_links_and_attachments`，验证崩溃跨重启恢复、受损包图片资源逐字节导出与损失清单、高危脚本链接/附件强制拦截。
  - 全量门禁：`cargo xtask gate` 通过。
- **提交号**：`901accf8`
- **残余未完成部分**：桌面端定时自动调用 `autoBackup` 的 UI 恢复提示条与系统级 `open`/ShellExecute 调用待桌面端迭代串联。

### 8. #449 `pitch.video`、#253 `insert.audioNote` — 纯 Rust 真实 MP4 视频容器编码与真实音频解析入包
- **改前问题**：
  - `pitch.video` 往 `.mp4` 路径写入的是 JSON 分镜文本，而非可播放视频容器；
  - `insert.audioNote` 仅拼接虚拟路径且未写入 `resourceRefs`，无法真实打包音频或通过 `export.saveAudio` 提取。
- **改后实现**：
  - `crates/export/src/video.rs` 实现纯 Rust 演说幻灯片渲染与 ISO BMFF / QuickTime `.mp4` 封装器（`ftyp` `mp42`/`isom`/`qt  ` + `mdat` 真实 JPEG 帧 + `moov`/`mvhd`/`trak`/`stbl` Photo-JPEG 视频轨），零外部工具依赖即可在 macOS/Windows 离线产出可播放 `.mp4`（显式 `.json` 仍输出分镜脚本）。
  - `insert.audioNote` 真实读取音频字节入包、纯 Rust 解析 RIFF/WAVE 头部精确计算 `durationMs`，并通过 `set_extension_with_refs` 写入原版标准 `resourceRefs`，跨机重开可用 `export.saveAudio` 逐字节导出。
- **验证证据**：
  - 集成测试：`pitch_video_mp4_writes_real_iso_bmff_video_container_not_json` 验证 `.mp4` 具有合法 `ftyp`/`mdat`/`moov`/`vide`/`jpeg` 容器头与 JPEG 帧，并用本机 `ffprobe` 独立验证视频流可解码、分辨率 1280×720 与精确时长；`audio_note_embeds_real_wav_computes_duration_and_exports_via_save_audio` 验证真实 WAV 1500ms 时长解析、删源重开后 `export.saveAudio` 逐字节还原。
  - 全量门禁：`cargo xtask gate` 通过。
- **提交号**：`a5bba4bd`
- **残余未完成部分**：麦克风实时采集录音与音频硬件回放（`audio.play`）待后续接入纯 Rust 跨平台音频采集/播放驱动（如 cpal）。

### 9. 开放 AI 适配层（`ai.provider`）及 #486 `ai.illustration`、#490 `ai.removeImageBackground`
- **改前问题**：
  - 导图内部所有 `ai.*` 命令均无法接入用户自选的本地模型、云端模型、自定义 API 或本地进程 Agent；讨论模式不阻止写入；`ai.createWithAI` 对无效链接仍生成固定模板分支；
  - `ai.illustration` 仅写入虚构的 `xmind://ai-generated/...` 地址，包内无真实 PNG；
  - `ai.removeImageBackground` 仅置布尔标志 `backgroundRemoved: true`，未对图片像素做任何透明通道处理。
- **改后实现**：
  - 新增纯 Rust 零额外依赖的 `crates/session/src/ai_provider.rs` 与 `ai.provider` 命令（登记入 `ENGINE_ONLY` 供 MCP/CLI 自动发现），支持 4 种开放协议：`openai-compat`（任意 OpenAI 兼容本地/云端网关，文本+图像）、`ollama`（原生本地离线接口）、`anthropic`（Messages 协议）、`command`（本地可执行程序 JSON stdin/stdout，绝不拼 shell，带超时终止）；密钥仅通过 `apiKeyEnv` 环境变量名引用，拒绝明文密钥。
  - 所有 AI 写操作命令统一接入讨论模式硬保护（`ai.agent.discussion` 开启时禁止修改文档）；`ai.createWithAI` 严格校验 `link`/`youtube` 链接与本地 `file` 路径；配置 `ai.provider` 后全部生成命令 100% 走真实自选模型调用，服务失败/不可达直接报错绝不降级伪造。
  - `crates/export/src/bg_remove.rs` 实现纯 Rust 像素级背景移除（外边界颜色估计 + BFS 连通域背景分割保护前景内部区域 + 1px Alpha 羽化 + 真实 RGBA PNG 编码）与图像真实性解码校验 `decode_image_info`。
  - `#486 ai.illustration` 调用自选图像模型（或离线标注 `unconfigured` 的真实 PNG），严格解码校验像素与尺寸后打包入 `.xmind`（`xap:resources/...`）；`#490 ai.removeImageBackground` 真实处理包内图片像素生成透明 RGBA PNG 并打包入包，撤销恢复原图。
- **验证证据**：
  - 单测：`crates/export/src/bg_remove.rs` 像素级去背单测通过；
  - 集成测试：`open_ai_provider_real_http_text_image_bg_removal_and_failure_guards` 起真实回环 HTTP 服务端（文本 + 图像）与真实本地进程适配器双端到端验证，核验真实 PNG 入包与重开导出、去背后四角 `alpha == 0` 且前景中心 `alpha == 255`、撤销恢复原图、讨论模式拦截、无效链接拒绝、服务关闭明确失败不生成假分支、拒绝明文 `apiKey`。
  - 全量门禁：`cargo xtask parity` 同步清单与 `cargo xtask gate` 全部通过。
- **提交号**：`e9313e54`
- **残余未完成部分**：桌面端 AI 模型配置面板 UI 与流式 token 逐字渲染待桌面端界面迭代补齐。

### 10. #27 `file.saveLocation`、#31 `file.versionHistory`、#33 `file.closeFile`、#108 `cloud.saveToCloud`、#109 `cloud.uploadLocal`、#112 `cloud.trash`、#116 `cloud.multiSheetUpload`、#118 `cloud.syncStatus`
- **改前问题**：
  - `cloud.saveToCloud` / `cloud.uploadLocal` / `cloud.multiSheetUpload` 仅在内存偏好中写标题和统计元数据，不保存真实 `.xmind` 包字节，重启 CLI 后列表为空；
  - `cloud.trash` 与 `cloud.syncStatus` 仅修改内存字段，不校验实体完整性，重连也不冲刷待同步队列或探测远端；
  - `file.saveLocation` 仅写偏好不影响 `file.save`；`file.versionHistory` 仅存于内存无法跨重启恢复；`file.closeFile` 未检查真实待同步队列。
- **改后实现**：
  - `crates/format-xmind/src/crypto.rs` 导出 `sha256_hex` 与 `hmac_sha256_hex`；新建 `crates/session/src/cloud_store.rs` 实现内容寻址（SHA-256）真实持久化云端仓库、写入后读回校验、孤儿 blob 垃圾回收、离线待同步队列落盘与重连冲刷、多画布真实切分打包，以及自托管 HTTP/HTTPS 同步端点协议（`POST /health` 与 `POST /files/upload` + 远端 SHA-256 核对）。
  - `cloud.saveToCloud` / `cloud.uploadLocal` / `cloud.multiSheetUpload` 全部传输并校验真实完整 `.xmind`/文件字节；`cloud.myWorks` 新增 `download`/`open` 跨会话下载还原；`cloud.trash` 恢复前强制验证 blob 完整且清空时物理清理孤儿文件；`cloud.syncStatus` 真实检查队列与端点连通性，端点不可达直接报错绝不假报在线。
  - `file.saveLocation` 接通 `file.save`（`local` 配合 `directory` 自动安全落盘，`cloud` 真实上传云端/离线入队）；`file.versionHistory` 持久化至共享版本库支持跨重启列出与校验恢复；`file.closeFile` 按真实 `pendingQueue` 发出警告并保留队列数据不丢失；`mm-cli` 默认绑定持久化云端目录。
- **验证证据**：
  - 集成测试：`cloud_persistence_roundtrip_multi_sheet_trash_and_http_sync_verified`（4 画布含附件包跨会话下载校验、多画布 3+1 拆包校验、回收站损坏拦截与垃圾回收、离线入队 + 真实回环 HTTP 服务冲刷校验 + 断连失败）、`save_location_version_history_and_close_file_sync_queue_protection`、`cli_cloud_persists_real_package_across_process_restarts`（真实双进程重启 CLI 验证）。
  - 全量门禁：`cargo xtask gate` 通过。
- **提交号**：`28c65f34`
- **残余未完成部分**：桌面端云端文件浏览列表 UI 与后台定时自动重连线程待桌面端迭代串联。

### 11. #95 `share.collaborate`、#96 `share.email`、#100 `share.publicLink`、#102 `share.publish`、#103 `share.invite`、#104 `share.manageAccess`、#105 `share.realtime`
- **改前问题**：
  - 7 项分享与协作命令均仅在内存偏好对象中修改布尔标记、成员数组或拼接虚拟 `xmind://` 链接，既不上传/导出真实文档，也没有跨会话邀请确认、角色鉴权、冲突检测、口令/过期验证或发布撤回。
- **改后实现**：
  - 新建 `crates/session/src/collab_store.rs` 依托持久化 `cloud_store` 仓库，为多用户跨会话协作提供统一的房间状态持久化、角色鉴权（`owner`/`editor`/`viewer` + `invited`/`accepted`/`declined`）、文档快照差异对比与无冲突三方合并、RFC-5322 MIME 邮件草稿封装、公开链接口令哈希与过期校验、以及静态网页托管与物理撤回。
  - `#95 share.collaborate` 真实打包并上传完整 `.xmind` 至共享仓库并支持另一会话 `action="join"` 鉴权拉取；`#103 share.invite` 支持跨会话 `list`/`accept`/`decline` 确认；`#104 share.manageAccess` 持久化角色变更并支持 `actor` 所有者鉴权与 `action="check"`；`#105 share.realtime` 实现 `push`/`pull`/`cursor` 多端同步、并发不同分支无冲突自动三方合并、并发改同一主题冲突拦截，以及移除成员后即时吊销读写权限。
  - `#96 share.email` 真实导出 `xmind`/`pdf`/`png`/`markdown` 附件并生成符合 RFC-5322 + MIME `multipart/mixed` 规范的 `.eml` 邮件草稿文件；`#100 share.publicLink` 持久化令牌、加盐 SHA-256 口令哈希、过期时间与下载开关并通过 `action="resolve"` 强制鉴权；`#102 share.publish` 真实生成含 SVG 的静态 `index.html` + `snapshot.xmind`，取消发布时物理删除目录并拒绝后续 `action="fetch"`。
- **验证证据**：
  - 集成测试：`crates/session/tests/it/share_ext.rs` 新增 `share_collaborate_invite_access_and_realtime_multi_session_conflict_sync` 与 `share_email_public_link_and_publish_produce_real_artifacts_and_enforce_revocation`，覆盖多会话邀请确认、只读成员越权拦截、并发三方合并与同节点冲突拦截、移除成员吊销访问、真实 PDF/PNG 附件与 `.eml` 校验、私密链接口令/过期/禁下载/吊销校验、静态发布网页 SVG 校验与取消发布物理删除。
  - 全量门禁：`cargo xtask gate` 通过。
- **提交号**：`437b9ffb`
- **残余未完成部分**：原生邮件客户端唤起集成与独立公网 HTTP/WebSocket 协作中继服务部署待后续服务端/桌面端扩展。

### 12. #5 `app.enterLicense`、#505 `account.signIn`、#512 `help.feedback`（35/35 项 P0 全部清零）
- **改前问题**：
  - `app.enterLicense` 仅检查字符集与长度即宣称激活成功；
  - `account.signIn` 仅检查邮箱格式即写入已登录，没有密码或服务端认证；
  - `help.feedback` 仅把反馈追加到内存列表即回报提交，既没有落盘诊断包，也没有区分草稿与真实送达。
- **改后实现**：
  - `#5 app.enterLicense`：接入独立可验证的 HMAC-SHA256 离线签名序列号校验（`MM-<PLAN>-<SERIAL>-<16位HMAC>`）与自托管 HTTP 验签端点（`POST /license/verify`），篡改签名或方案不匹配立即拒绝；旧格式非签名序列号诚实标注 `verified: false, verificationMode: "unverified_legacy_key", openSourceFree: true`（在 `requireVerified: true` 时直接拒绝）。
  - `#505 account.signIn`：接入本地持久化加盐万轮迭代 SHA-256 凭据库（`accounts.json`，绝不明文存储密码）支持 `register`/`login`，以及自托管 HTTP 认证端点（`POST /auth/login`）；错密码/未注册立即拒绝；无凭据本地名片模式诚实标注 `verified: false, authMode: "local_profile_unverified"`（在 `requireVerified: true` 时直接拒绝）。
  - `#512 help.feedback`：每次调用均生成脱敏诊断包 JSON 原子落盘至磁盘，明确区分 `draft_saved`（无端点仅保存草稿）、`awaiting_confirmation`（有端点待 `confirmSend: true` 确认）与 `delivered`（用户确认后经 HTTP POST 真实送达并拿到远端工单号）。
- **验证证据**：
  - 集成测试：`license_hmac_verification_and_http_endpoint_reject_forged_keys`、`account_signin_real_credential_auth_and_feedback_draft_vs_http_delivery`。
  - 全量门禁：`cargo xtask gate` 通过。
- **残余未完成部分**：OAuth2 浏览器回调流与桌面端反馈预览确认弹窗待桌面端 UI 迭代衔接。


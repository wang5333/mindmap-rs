# P1 真实性开发进度记录（W4：链接/媒体/图片/贴纸插画/公式/标记 + 选择）

本文件按批次记录 `docs/audit-543/remaining.tsv` 中 W4 负责的 20 项 P1 的真实改造、验证证据与 Git 提交号。
工作树 `/Users/a33/.codex/worktrees/p1s4-media/code/mindmap-rs`，分支 `codex/mindmap-p1-media`，基线 `6f341675`。

---

## 批次一：#154 `select.boundaries`、#156 `select.equations`（2 项 P1）

- **改前问题**：两条命令只返回外框/方程的标识列表，不写任何可操作的选区状态（`select.boundaries` 甚至不返回桌面多选消费约定的 `topics` 数组），审计判定「部分实现」。
- **改后实现**：
  - `ViewState` 新增 `canvas_selection: Option<CanvasSelection>`（`crates/session/src/lib.rs`），`CanvasSelection` 携带 `kind`（`boundaries`/`equations`）、画布序号、文档序去重的宿主主题 ID 与对象级 ID。
  - `select.boundaries` 返回值补齐 `topics`（外框宿主主题 ID，文档序去重），与其他 `select.*` 命令的桌面消费形态一致；外框对象 ID 写入 `selection.objects`。
  - `select.equations` 同样写入选区状态，`topics`/`objects` 均为方程主题 ID，并整体替换上一次的选区。
  - 两条命令 `effect` 由 `Query` 更正为 `View`（写临时交互状态、不改文档、不进撤销历史）。
- **验证证据**：`crates/session/tests/it/p1_media.rs`
  - `p1_select_boundaries_writes_actionable_canvas_selection`：选择前无状态；选择后状态 kind/topics/objects 与返回结果一致；选区主题 ID 驱动多选编辑命令 `text.fontSizeUp` 返回 count=1 并可撤销；`select.boundaries` 执行前后 `doc().revision()` 不变。
  - `p1_select_equations_writes_selection_and_replaces_previous`：方程选区替换外框选区并可往返替换；选择本身不改动文档修订号。
- **commit**：见下方提交记录。

---

## 批次二：#243 `link.webDisplayMode`、#244 `link.refresh`、#245 `link.resetEmbedSize`、#246 `insert.embedLink`、#250 `link.open`、#278 `insert.webVideo`（6 项 P1）

- **改前问题**：
  - `link.refresh` 只更新本地状态，网页链接从不抓取目标页；
  - `link.webDisplayMode` 只写 mode 键，preview/embed 没有任何真实链接卡片内容；
  - `insert.embedLink` 只写死 href + mode=embed，不解析任何 oEmbed/og/iframe 元数据，审计判定「写入链接和嵌入元数据，但内容展示未接通」；
  - `insert.webVideo` 只存网址和播放器尺寸，无播放入口（embedUrl）与缩略图，且错误地写顶层 `linkPreview` 字段而非原版扩展；
  - `link.open` 的 open/copy 动作不明确区分引擎层与系统层边界；
  - `link.resetEmbedSize` 尺寸重置可用但缺少事务级验证。
- **改后实现**：
  - 新增 `crates/session/src/commands/link_fetch.rs` 真实抓取管线（零新增依赖）：http 走纯 `TcpStream` HTTP/1.1（含 chunked 解码），https 经系统 curl（不经 shell），最多 5 次重定向，1.5 MiB 封顶，超时/非 2xx/非网页全部明确报错；解析 `<title>`、`og:*`/`description` meta、`link[rel=alternate][type*=oembed]` JSON 端点与 iframe 嵌入地址。
  - `link.refresh {fetch:true}`：真实抓取目标页，标题/描述/站点名写入 `org.xmind.ui.linkPreview` 扩展（docs/format/02 §13.2），预览图与 favicon 真实下载并 `stage_resource` 打包进文件包；目标不可达整体报错回滚。
  - `link.webDisplayMode {mode:preview|embed, fetch:true}`：切换显示方式时真实抓取并缓存预览元数据；icon 不抓取。
  - `insert.embedLink`：默认 `fetch:true` 真实抓取——发现 oEmbed JSON 端点时真实请求之，采用其 title/thumbnail/html-iframe-src/width/height；缩略图真实打包；离线目标明确报错不写入任何东西；`fetch:false` 显式离线插入并如实报告 `fetched:false` 且不伪造标题。
  - `insert.webVideo`（迁入 rich_elements.rs，tools_ext 孤儿函数已删除）：默认真实抓取 `og:video` 播放入口与 `og:image` 缩略图，缩略图字节打包进文件包；写 `org.xmind.ui.webVideo` 扩展 `{url,thumbnail,embedUrl}`（docs/format/02 §13）与 linkPreview 视频模式；离线明确报错；`fetch:false` 时如实报告 `fetched:false` 且无伪造缩略图。
  - `link.open`：open/copy 如实报告交接边界——`handoff: "desktop.system_open"` / `"desktop.clipboard"`，`launched: false`（引擎层不谎报完成系统打开），copy 返回 `copyPayload`；edit/remove 保持真实状态转换。外部网页按既有安全模型需 `confirmed:true` 才会 opened:true。
  - 注册表补 `fetch` 参数并把 `insert.webVideo` 指向新实现；`link.resetEmbedSize` 行为本身正确，补齐事务级测试。
- **验证证据**（`crates/session/tests/it/p1_media.rs`，全部用本地回环 TCP 真实 HTTP 服务验证）：
  - `p1_link_refresh_fetches_real_metadata_over_loopback`：回环抓取 OG 元数据、预览图字节打包进包且与原图逐字节一致、撤销后扩展还原、保存重开重读后字节仍逐字节一致；
  - `p1_link_refresh_offline_target_errors_and_rolls_back`：无监听回环端口明确报错、文档修订号不变、无半个扩展；
  - `p1_insert_embed_link_fetches_oembed_and_packs_thumbnail`：oEmbed JSON 端点被真实请求，title/width/height/embedUrl 来自响应，缩略图打包逐字节一致，离线目标报错且原链接不变，逐步撤销后 href 全清；
  - `p1_insert_web_video_fetches_thumbnail_and_player_metadata`：og:video 播放入口与缩略图真实抓取打包、webVideo 扩展与 linkPreview 视频模式齐备、保存重开往返字节一致；
  - `p1_reset_embed_size_restores_default_after_custom_size_and_undoes`：900×700 → reset → 480×271，撤销还原 900、重做回 480，mode 不受损；
  - `p1_link_open_reports_desktop_handoff_and_real_transitions`：handoff/copyPayload/launched 边界断言 + edit 撤销还原；
  - `p1_web_display_mode_preview_caches_real_metadata`：preview 模式真实缓存元数据、icon 移除 mode、抓取失败整体回滚。
- **受限项（如实汇报）**：https 抓取依赖系统 curl 存在；预览图下载失败时降级保留远端 URL 并在 `degraded` 中如实说明；iframe/oEmbed 解析只覆盖 HTML 静态标签与 JSON 端点，不执行 JavaScript（与「禁止内嵌浏览器」硬约束一致）。嵌入内容的实际画面展示属 desktop 层接线。
- **commit**：见 git log。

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

## 批次三：#254 `audio.play`、#262 `marker.custom`、#263 `marker.legend`（3 项 P1）

- **改前问题**：
  - `audio.play` 只写播放状态偏好，从不读取音频资源本身（审计判定「模拟结果」）；
  - `marker.custom` 只在偏好里登记 `{id,name,color}` 伪目录，无文件导入、无分组管理、无资源打包、不写 `customMarkerGroups`；
  - `marker.legend` 只记录开关与说明文字，不统计画布真实使用、不支持移动位置、与导出无任何接线说明。
- **改后实现**：
  - `audio.play`：真实从文件包读取 `xap:` 音频字节，魔数识别 wav/mp3/m4a/ogg/flac，WAV 解析 fmt/data 计算真实时长、m4a 扫描 mvhd box；播放前校验资源就绪与格式可识别，损坏/缺失/未知格式明确拒绝；维护 positionMs 播放位置（pause 保持、stop 归零）；返回 `actualPlayback:false, playbackHandoff:"desktop.audio_output"` 如实汇报真实发声属系统层。
  - `marker.custom`：完整动作集——`import`（png/jpg/svg/xrb 真实读字节、魔数/XML 校验、xrb 按 zip 容器解出第一张图片（stored 条目；压缩条目如实报错）、字节 `stage_resource` 真实打包进文件包）、`apply`（组内互斥应用）、`createGroup`/`renameGroup`/`deleteGroup`（使用中拒绝，force 清除引用、资源字节按数据不丢原则保留）/`move`/`list`，分组真实写入画布 `customMarkerGroups`（docs/format/02 §11.3）；无 action 兼容形态升级为程序化生成原创 SVG 徽标（颜色+首字符参数化）真实打包。中文等非 ASCII 名称经码位转写生成互不冲突的标记 ID。
  - `marker.legend`：真实遍历画布统计使用次数生成 `entries`（markerId/kind/group/count/name/firstTopic，自定义名称取自 customMarkerGroups，说明文字覆盖优先）；`x`/`y` 移动位置持久化；enabled 未给时保持当前可见性；返回 `renderedByExport:false, renderHandoff:"export-and-desktop"` 如实汇报导出绘制接线边界。
- **验证证据**（`crates/session/tests/it/p1_media.rs`）：
  - `p1_audio_play_validates_real_resource_format_and_duration`：真实 WAV 字节往返，`format:"wav"`、`realDurationMs≈1500`、资源就绪；pause 记录 positionMs=600、status 只读；构造损坏音频拒绝播放；
  - `p1_marker_custom_import_packaging_and_group_management`：PNG/SVG 导入字节逐字节一致、customMarkerGroups 结构、组内互斥、组间移动、使用中拒删、force 清除引用且资源字节保留、保存重开全部保持、撤销/重做链条；
  - `p1_marker_custom_imports_xrb_zip_and_jpeg`：xrb(zip) 解包 png 字节逐字节一致、jpeg 魔数识别；
  - `p1_marker_legacy_flow_upgraded_to_real_packaging`：兼容形态生成真实 SVG 矢量资源（含传入颜色）并打包；
  - `p1_marker_legend_computes_real_usage_and_positions`：entries 真实计数（priority-1 ×2）、未使用标记缺席、自定义名称解析、位置持久化与移动、说明覆盖、撤销恢复可见性。
- **受限项（如实汇报）**：xrb 压缩条目不解压（无 zip 依赖权限）；mp3/ogg/flac 只识别格式不计算时长（如实为 null）；图例在导出 SVG/画布上的实际绘制待 W2/桌面渲染层接线。
- **commit**：见 git log。

## 批次四：#264 `insert.sticker`、#265 `insert.illustration`（2 项 P1）

- **改前问题**：两命令只写 `xap:resources/stickers/<id>.svg` 样式的引用字符串，包内无任何资源字节（幽灵引用），任何字符串都当作合法贴纸 ID 接受，没有素材库、没有目录、没有搜索。
- **改后实现**：
  - 新增 `crates/session/src/commands/art_assets.rs` **原创程序化矢量素材库**（未复制任何原版资源）：贴纸 13 类 × 36 = 468 个、插画 12 类 × 20 = 240 个。每个素材由确定性参数（9 个原创几何形状族 × 4 套原创配色 × 旋转角 × 类别签名环/分层场景构图）实时生成 SVG 字节；同一 ID 永远得到同一字节，可逐字节验证往返。
  - `insert.sticker`/`insert.illustration`：素材 ID 必须在库中（未知 ID 明确报错并给出相近建议）；SVG 字节 `stage_resource` 真实打包进文件包，主题 image 对象引用包内 xap 资源并带 stickerId/illustrationId；`:categories` 返回真实类别目录（13/12 类及数量），`:search <关键词>` 支持中英文关键词检索（按空白分词 AND 匹配 ID/名称/关键词/类别）。
  - 单元测试 4 项（目录规模与 ID 唯一性、确定性生成、中英文搜索）+ 集成测试 2 项。
- **验证证据**（`crates/session/tests/it/p1_media.rs`）：
  - `p1_insert_sticker_real_vector_packaged_and_roundtrip`：13 类 468 目录核验；插入后包内字节为真实 SVG（64×64 viewBox）；file.saveAs + Session::open 重开字节逐字节一致；撤销移除/重做恢复；未知 ID 报错含相近建议；英文 cat 与中文「美食」关键词真实命中；
  - `p1_insert_illustration_real_vector_packaged_and_roundtrip`：12 类 240 目录核验；分层场景构图（linearGradient）核验；字节往返逐字节一致；搜索命中；同 ID 两次生成字节逐字节一致（确定性）。
- **受限项（如实汇报）**：素材为程序化原创几何构图而非手绘美术作品（这是硬约束「必须全新创作」的直接满足）；关键词搜索为子串匹配，不做语义联想。
- **commit**：见 git log。

## 批次五：#275 `insert.equation`、#276 `equation.resize`（2 项 P1）

- **改前问题**：`insert.equation` 只把 LaTeX 字符串存进错误命名的 `org.xmind.ui.equation` 扩展，完全不排版、无渲染图、无打包资源（审计判定「只记录 LaTeX 内容」）；`equation.resize` 只是往扩展里写两个数字（「只更新尺寸字段」）。
- **改后实现**：
  - 新增 `crates/session/src/commands/equation_typeset.rs` **真实 LaTeX 子集排版器**（零依赖、无 unsafe/unwrap/expect/panic）：支持希腊字母（大小写）、上下标（含 `x_i^2` 组合）、`\frac`（分子分母居中 + 数学轴横线）、`\sqrt`（覆盖横杠 + 斜钩折线）、`\sum/\prod/\int`（放大字形）、二元运算符间距、`\times/\cdot/\div/\pm/\mp/\le/\ge/\ne/\approx/\infty/\partial/\nabla/\in/\subset/\cup/\cap/\to`、`\sin/\cos/\tan/\log/\ln` 等函数正体、`\text` 正体文本；不支持命令/括号不配对/重复脚标/嵌套超 48 层全部如实报错。输出为几何精确的绝对定位 `<text>` 字形（数学斜体/正体、真实字号缩放与基线偏移）+ `<rect>` 分数线 + `<polyline>` 根号钩——非占位图。
  - `insert.equation`：排版失败明确报错且**不写任何状态**；成功后 SVG 字节 `stage_resource` 打包为 `isMathJaxImage:true` 图片（align/lockRatio 齐备），LaTeX 源写 `org.xmind.ui.mathJax` 扩展（docs/format/02 §13），顺带清理旧错误扩展名。
  - `equation.resize`：由目标尺寸反推字号缩放系数（宽度优先），重新排版并重打包新矢量资源，image 对象同步；缩放比例如实返回。
- **验证证据**：
  - 单元测试 11 项（`equation_typeset`）：斜体、分数线/横杠/根号钩存在性、分子在分母上方（真实 y 坐标）、上标缩小且高于基线、下标低于基线、希腊字母与函数逐字形、二次公式复合排版、不支持命令报错、括号失衡报错、病态 60 层嵌套明确拒绝、确定性输出。
  - 集成测试：`p1_insert_equation_typesets_real_vector_and_roundtrips`（SVG 打包逐字节往返、mathJax 扩展、无错误扩展名残留、撤销/重做、失败零副作用、small<large 真实尺寸差）；`p1_equation_resize_retypesets_and_scales_real_vector`（2 倍缩放命中目标宽度、新旧资源字节不同且旧资源保留、SVG 内字号真实放大 >1.5×、撤销恢复原始引用与尺寸）。
- **修复记录**：clippy 清理 `pending_script` 死代码时误删主循环兜底分支导致解析死循环（表现为全量测试挂起），已修复兜底分支并回归全绿。
- **受限项（如实汇报）**：LaTeX 子集不覆盖矩阵/多行对齐/定界符自适应（遇之如实报错）；`\frac/\sqrt` 操作数沿嵌套路径传递有界深度（48 层硬上限，防栈溢出）；导出 SVG 时图片经既有 svg_with_images data URI 通道嵌入（既有管线）；桌面端实际展示由渲染层负责。
- **commit**：见 git log。

## 批次六：#267 `image.change`、#269 `image.rotateLeft`、#272 `image.border`、#273 `image.shadow`、#274 `image.opacity`（5 项 P1）

- **改前问题**：
  - `image.change` 不校验字节格式（伪造扩展名/损坏内容都接受）、空文件不拦截、尺寸不取真实解码值、src 直链形态无任何防护；
  - `image.rotateLeft` 只写角度状态，布局输入完全不感知旋转（90°/270° 宽高不交换）；
  - `image.border/shadow/opacity` 状态写入正确但无渲染接线说明，缺事务级端到端验证。
- **改后实现**：
  - `image.change`（自 tools_ext 迁入 link_image.rs，注册表改指向，孤儿函数删除）：先完成全部读取与校验再动状态——空文件/非图片魔数/扩展名与内容不符全部明确报错且**零副作用**；格式魔数识别 png/jpg/gif/webp/svg；宽高缺省自动取 PNG/GIF/JPEG 真实解码尺寸；旧资源字节按数据不丢原则保留并如实报告 `oldResourceRetained`；清除 stickerId/illustrationId 残留；拒绝公式渲染图。
  - `image.rotateLeft` 状态机（0/90/180/270 循环、归位删键、拒绝公式图）保持，**布局输入真实接通**：`crates/layout/src/tidy.rs` 图片占位宽高在 90°/270° 互换（`rotation.rem_euclid(180) != 0`），文本与图片的环绕排版随旋转真实变化。
  - `image.border/shadow/opacity`：校验（hex 颜色、非负宽度、0–1 不透明度）与同值 `changed:false` 如实报告保持；返回新增 `renderHandoff: "export-render-pipeline"` 如实说明渲染输出属渲染层接线；撤销链与保存重开往返全覆盖。
- **验证证据**（`crates/session/tests/it/p1_media.rs` 全部通过）：
  - `p1_image_change_replaces_real_bytes_and_roundtrips`：替换后包内字节与新 PNG **逐字节一致**、尺寸自动取真实解码 24×16、旧资源保留、撤销/重做引用往返、保存重开逐字节一致、伪造 PNG 明确拒绝且 revision 不变、公式图拒绝；
  - `p1_image_rotate_left_swaps_layout_dimensions`：**布局层断言**——100×40 图片旋转 90° 后布局 rect 真实变为 40×100（宽高互换）、四次归位还原、撤销恢复 90°、公式图拒绝；
  - `p1_image_border_shadow_opacity_state_roundtrip_and_handoff`：样式字段写入与校验、同值 changed:false、撤销链逐步还原、保存重开全字段往返、`file.export.svg` 真实产物含 `<image>` 且 data URI 真实嵌入。
  - `cargo test -p mm-layout` 全绿（22 项），无回归。
- **受限项（如实汇报）**：旋转/边框/阴影/不透明度的 **SVG/光栅渲染输出**属 W2 渲染层（crates/export 禁碰）——**渲染层待 W2 合并后复验**；mm-layout 的 dev-dependencies 无 serde_json 且禁止新增依赖，故旋转布局测试以 session 层集成测试端到端验证（不新增 layout 单测）。
- **commit**：见 git log。

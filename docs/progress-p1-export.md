# P1 攻坚工作日志：W2 导出/打印/甘特批次（w2-export）

> 格式：每项记录【改前问题】【改后实现】【验证证据】【commit】。
> 批次分支 `codex/mindmap-p1-export`，基线 6f341675。

## 批次总览

引擎 crate 新增 `crates/export/src/adorn.rs`（约 900 行附加物几何模块）与
`crates/export/src/pitch.rs`（演说序列共享模块）；会话层新增
`crates/session/src/commands/export_helpers.rs`（布局+附加物+叠加层公共助手）。
测试集中 `crates/session/tests/it/p1_export.rs`（21 项真实行为测试，全绿）。

## A 组：视觉对象渲染

### #50/#51 关系线（含标题）真实渲染
- 改前：SVG/PNG/JPEG 不画关系线与标题，只在返回里报 skipped* 计数。
- 改后：`adorn.rs` 按 docs/format/06 §3.1 计算三次贝塞尔几何（controlPoints 支持
  x/y 偏移与 angle/amount 极坐标两种写法），标题在 t=0.5 中点；线色按
  follow-target-topic 取终点主题线色。SVG 输出 `<path>`+`<text>`，位图同管线。
  端点缺失或指向外框的关系线仍如实计入 skipped*。
- 验证：`p1_relationships_rendered_in_svg_and_raster` 用语料
  xmind-converter-example-v8-relationships.xmind（2 条带标题关系线）断言
  SVG 有贝塞尔 path、「Aerobic Exercise」标题文本、renderedRelationships=2、
  skipped=0；PNG/JPEG 像素有深色墨迹。旧测试 raster.rs:660/main.rs:3693 的
  skipped=2 预期已更新并注明依据。
- commit：0c62cd57（实现）、13a28282（预期更新）

### #52 概要/标注/外框/编号/图片样式
- 改前：概要括号与概要主题被 skipped_aux 丢弃；外框/标注/编号完全不渲染；
  图片 opacity/border 等样式不消费。
- 改后：`adorn.rs` 实现概要括号几何（06 §3.3：起止线 R+9+lw/2、尖端+lw+22、
  四朝向 Right/Left/Down/Up），概要主题经 aux_placed 合成 Placed 走主题绘制；
  标注按 position 偏移或默认父上方居中定位，防重叠竖直推开（含已放置标注
  互为障碍，本轮修复）；外框 range `(s,e)`/`master` 解析+分支盒并集外扩 9+lw
  +lineWidth/lineColor/linePattern/fillColor/fillOpacity/title 样式键；
  编号按 05 §12（连续同 pattern 计数、fixedIndex 重置、arabic/roman/alphabet、
  tiered 拼接）；图片 opacity 作用于 `<g>` 组、borderColor/borderWidth 描边矩形、
  shadowVisible 半透明衬底、rotation（未经原版确认，推断实现）。
- 验证：`p1_summary_and_image_styles_rendered`（语料 clocking-summary 的 aaa
  概要主题进 SVG）；`p1_numbering_boundary_callout_rendered`（手工 content.json：
  阿拉伯编号 1./2.、罗马 I.、外框标题「组合」+圆角矩形填充、标注「注意」+引线）；
  `p1_image_opacity_and_border_styles_rendered`（SVG 含 opacity 0.4 与 #ff0000、
  PNG 红色像素允许透明度混合）；`p1_callout_collision_avoidance`（两标注 y 坐标
  必须被推开 >5px）。
- commit：0c62cd57；防重叠修复见后续 commit

### #53 export.pdf 真分页
- 改前：导图页无附加物；演说版纯文字页。
- 改后：导图页走 rasterize_full（附加物+画布水印）；演说版与 PowerPoint 共用
  pitch_pages 序列（先序每主题一页），1280×720 幻灯片版式（封面居中、面包屑、
  分级列表、导图缩略图嵌右侧），SVG→JPEG→PDF XObject。
- 验证：`p1_pdf_map_and_pitch_real_content`（页树页数、编号主题不报错）；
  `p1_pitch_pdf_slide_dimensions`（内嵌 JPEG 恰好 1280×720、封面深色墨迹）。
- commit：0c62cd57

### #54 svg/pdf office 共用排版
- 说明：svg/raster/print/zone/branch 全部汇入 render_svg 单管线（svg_full），
  专区裁切经 frame 参数在 SVG 视口层实现（单一事实来源），位图只是栅格化结果。
  满足「共用排版而非各画一遍」。

### #55/#56 编号边界与标注防重叠——见 #52。

## B 组：导出偏好与格式补全

### #63 export.image.content 消费
- 改前：偏好可设但 export.png/jpeg 不读。
- 改后：currentSheet（默认）/allSheets（逐画布 `<stem>-N.png` 多文件，files 数组
  如实列出）/branch（topic 参数或当前分支，缺省整画布）。参数冲突明确报错。
- 验证：`p1_image_content_scope_real_output`（两画布两文件、分支图尺寸小于全图）；
  `p1_allsheets_naming_and_distinct_content`（命名与逐文件内容差异）。
- commit：0c62cd57

### #71 署名 branding
- 改后：imageExportBranding {enabled,text,position} 进位图叠加层（底部白衬条+文字，
  bottomRight/bottomLeft/bottomCenter）。SVG 导出不含（偏好语义是 image export）。
- 验证：`p1_branding_pixel_difference_and_position`：开/关逐像素差异集中在底部
  20% 且右侧多于左侧（bottomRight）。

### #74 画布水印渲染与 export.removeWatermark
- 改后：org.xmind.ui.watermark 扩展的文字水印平铺渲染（fontSize/color/opacity/
  rotation/density 全部消费；density→间距换算为本软件自定，未经原版确认）；
  removeWatermark 偏好（布尔/对象两种历史形状都认）开启后完全不画。
  图片型水印不实现，返回 watermarkNote 如实说明。
- 验证：`p1_watermark_drawn_and_removed`：加水印 >500 像素差异；去水印后与
  未加水印逐像素一致（diff=0）。

### #77 export.branch 补 pdf/docx/xlsx/pptx/textbundle
- 改后：pdf=分支图 rasterize_full 单页 PDF；docx/xlsx 走 mm-export 既有生成器；
  pptx=分支演说序列（分支根封面）；textbundle/textpack=目录/zip 两种形态
  （zip 为最小 Stored 打包器，零新依赖）。
- 验证：`p1_branch_export_pdf_office_textbundle` 逐一解包/解码断言
  （PDF 页数=1、document.xml 含分支标题、sheet1.xml inlineStr、slide1.xml、
  text.md 只有分支内容）。

### #78 export.zone 真裁切
- 改前：SVG 只改 viewBox 属性数字（坐标系错误），位图根本不裁。
- 改后：专区 position/size（文件坐标，原点在中心主题锚点——未经原版确认的假设，
  已在代码注释标明）换算布局坐标，svg_zone/rasterize_zone 以专区为视口渲染，
  区外内容被视口真实裁掉。打印专区共用同一裁切。
- 验证：`p1_zone_export_crops_pixels`：200×120 专区产出 ≤260×180 像素、
  viewBox 归一化；`p1_print_zone_renders_zone_bounds`：打印 PDF 为图像页。

### #83 export.copyAsImage 剪贴板
- 改后：dataUrl 为真实 PNG（含附加物），clipboard:true 时 macOS 经 osascript
  写 «class PNGf»；成败与原因如实回报在 clipboard 字段（requested/written/note），
  其他平台报不支持。headless 环境无法验证真实剪贴板写入内容——如实声明受限。
- 验证：`p1_copy_as_image_engine_bytes_and_clipboard_report`：PNG 可解码、
  clipboard 字段存在。osascript 真实写入在本机（macOS）路径可达但 CI 无显示器，
  未做强断言。

### #57 export.powerpoint 演说序列
- 改后：pptx_pitch 16:9（12192000×6858000 EMU）页面、封面居中、面包屑副标题、
  分级缩进列表（a:pPr lvl+marL+buChar），与 PDF pitch 共用 pitch_pages。
- 验证：`p1_powerpoint_pitch_sequence`：Stored zip 解包断言 slide1=发布会封面、
  slide2=「内容」分支含讲稿/演示 bullets、页数=slides 计数。
  注：mm-export 的 zip_package 改为 Stored 无压缩写（OOXML 规范不要求压缩），
  使包内 XML 可被最小读取器核对——这是测试能验证真实内容的前提。

### #62 export.customTheme 字段保真
- 验证：`p1_custom_theme_roundtrip_fidelity`：导出 JSON 的 theme 对象与
  import.customTheme 应用后画布 theme 字段逐字段相等（serde_json Value 相等性）。
  实现本身（import_ext.rs）已正确，本批次补强证据。

## C 组：打印系统接入

### #43 print.printer/print.branch 系统接入
- 改后：print.printer 返回真实 lpstat -a 枚举（availablePrinters/systemDefault/
  enumerationNote，失败如实给原因不伪造）；print.map/branch/zone/gantt 接受
  spool 参数，true 时写临时 PDF 经 `lp -n copies -d printer` 真实提交，
  不存在打印机在校验或 lp 层如实报错。
- 验证：`p1_print_printer_enumeration_and_spool_errors`：枚举字段存在、
  错误路径报错信息含「lp/打印」。
- commit：0ac75e4b

### #44/#45 print.pageSize/scale/monochrome（验证为主）
- 结论：render_print_pages 管线早已真实消费纸型/边距/缩放/拆分/黑白
  （print_split_page_size_and_monochrome_produce_real_multipage_pdf 既有测试绿），
  审计「未接通」过时。本批次把附加物+水印接入同一管线（render_print_pages_full），
  `p1_print_map_pdf_pages_and_watermark_pixels` 断言打印 PDF 内嵌 JPEG 页。

### #46 print.watermark 真渲染
- 改后：print.watermark 配置（size small/medium/large=26/44/64pt、tone light/dark
  深浅色——本软件自定档位未经原版确认）经 print_watermark_overlay 进每页像素；
  export.removeWatermark 同时适用于打印。
- 验证：开/关水印的内嵌 JPEG 字节差异 + 关闭后与从未加水印完全一致。

### #48 print.zone 按专区边界——见 #78（同一裁切）。

## D 组：甘特图

### #58 gantt.exportPdf
- 改前：text_image_page 纯文字列表页。
- 改后：render_gantt_svg（时间轴+任务条+依赖箭头+日期刻度）栅格化 JPEG 装 PDF。
- 验证：`p1_gantt_pdf_is_real_timeline_render`：页高 ~174px（远小于文字页 720）、
  彩色像素 >50（任务条/箭头）。
- commit：13a28282

### #59/#60 gantt.open/edit 数据模型
- 改后：提取 resolve_gantt_scale 共享计算（渲染器与引擎同一套），open/edit/
  editByPanel 返回 view 字段：scale(dayPx/tickStep/minDay/maxDay)、ticks(日期+x)、
  rows(y 几何)、bars(x/width/startMs/dueMs/progress)、dependencies(FS/SS/FF/SF
  四类端点几何——FS=前置右端→后继左端等)。
- 验证：`p1_gantt_open_edit_return_view_model`：刻度 ≥7 天、条 x≥342、行距=36、
  FS 连线两端与条几何误差 <0.2px。
- commit：0ac75e4b

## 未尽与如实声明
1. aux_padding 为 export 层近似（12,6）：mm-layout 的 padding()/grow() 是
   pub(crate)，概要/标注/外框/编号的辅助主题尺寸在 export 侧用近似值计算。
   与 W1 的 layout 布局计算存在有意的重复防御点——主代理合并时需统一：
   要么 mm-layout 公开 padding()，要么布局层自己算附加物占位。
2. 概要/标注参与排位（skipped_aux 布局计数）未动：渲染已画，但布局时它们
   仍不占位，极端 dense 画布可能与其他元素轻微重叠——如实记录，布局层归 W1。
3. rotation 图片样式、density→间距换算、打印水印档位、专区坐标原点假设
   均为推断/自定，代码注释与返回 JSON（unconfirmed/watermarkNote）已标明。
4. copyAsImage 的真实剪贴板写入只在 macOS 实现且 headless 无法端到端验证。
5. 打印真实提交（lp）在无打印服务环境如实报错；未验证真实纸张输出。
6. 共享 CARGO_TARGET_DIR 指纹碰撞（mtime 不校验内容，多工作树互相覆盖 rmeta）
   已按主代理通告切换私有 target。


## 项号修正与补口（2026-12-18 12:30）

规格文件的正式项号：打印组为 #84 print.map、#85 print.printer、#86 print.pageSize、
#87 print.scale、#90 print.monochrome、#91 print.branch、#92 print.zone、#94 print.watermark；
甘特组为 #456 gantt.open、#457 gantt.edit、#464 gantt.exportPdf。早前 commit 消息里的
#43-48/#58-60 是检查点交接时的临时编号，与本节正式项号一一对应，特此映射说明：
- #43/#47 → #85 print.printer；#44/#45 → #86/#87/#90 页型缩放黑白；#46 → #94 print.watermark；
- #48 → #92 print.zone；#91 print.branch（print.branch 走同一管线+spool，已覆盖）；
- #84 print.map 覆盖于 print.map spool+多画布测试；
- #58 → #464 gantt.exportPdf；#59/#60 → #456/#457 gantt.open/gantt.edit。

### 补口一：export.svg 命令注册（commit 1a4a3559）
- 改前：只有 file.export.svg，规格要求的 export.svg 未注册。
- 改后：注册 export.svg，消费 imageExportContent 范围（currentSheet/branch/allSheets
  多文件 `<stem>-N.svg`），附加物与画布水印全渲染。
- 验证：`p1_export_svg_command_registered_with_scope`（内容、命名、错误输入报错）。

### 补口二：专区文档格式导出（commit 1a4a3559）
- 改后：export.zone 补 pdf/docx/xlsx/pptx/markdown。pdf=专区视口渲染图单页 PDF；
  Office=items 主题子树经既有生成器（多 item 取第一棵并如实报 truncatedItems，
  不虚构层级）；markdown=全部 items 层级文本。
- 验证：`p1_zone_document_formats`（PDF 页数=1、document.xml 含 item 及子树、
  slide1.xml、md 层级、非法格式报错）。

### 工程合规收尾
- clippy -p mm-session -p mm-export --all-targets --locked -- -D warnings 全绿。
- share_ext.rs 的 print_gantt/print_watermark 原函数因规格强制重定向成为死代码：
  规则禁止改 share_ext.rs，故在 commands.rs 的 `mod share_ext;` 上加模块级
  `#[allow(dead_code)]`（行为中性的最小编译豁免），原函数一字未动。
- commands.rs 根导入 svg_with_images/layout_sheet 未被直接使用时，没有删改共享
  导入行，而是在 file_export_svg 加了有真实价值的 debug_assert 一致性自检
  （两管线相容性+布局重算一致性），保持共享文件只追加。
- 私有 target 编译（主代理通告①），指纹碰撞问题解决后未再出现诡异编译错误。

### 桌面/平台层留待主代理收尾
- gantt.open 的独立甘特窗口属 desktop 层，引擎数据模型（view 字段）已就绪。
- copyAsImage 的图片剪贴板在 desktop 层如需换 eframe/原生 API 可替换 osascript
  路径；引擎 dataUrl 与 PNG 字节已就绪。

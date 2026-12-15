# 02 content.json 字段说明

依据标记同 01：「包内·核心」（核心数据层的序列化/反序列化代码）、「包内·标记表」（标记分组数据脚本）、「包内·备注」（备注编辑器脚本）、「包内·模板」（自带模板统计）、「包内·旧版」、「推断」。本文没有来自「官网」的条目。

总规则（包内·核心）：
- 顶层是**画布（sheet）对象数组**。
- 原版读取时逐字段检查类型，类型不对的字段丢弃并记警告；不认识的字段**不保留**（推断：反序列化只取已知字段）。本项目要求原样保留，写入端应对所有字段透传。
- 下表「写出顺序」就是原版序列化输出的顺序，读取不依赖顺序。
- 未写出的字段等于取默认值；原版只在值非默认时写字段（推断：序列化函数对空值/默认值做了跳过）。

---

## 1. Sheet（画布）

| 字段 | 类型 | 取值/说明 | 依据 |
|---|---|---|---|
| `id` | string | 唯一 id（通常是 UUID 或 26 位十六进制） | 包内·核心、模板 |
| `revisionId` | string | UUID，每次画布变更时更新 | 包内·核心 |
| `class` | string | 固定含 `"sheet"`，可再带别的类名，空格分隔；读取时去掉 `sheet` 得到用户类名 | 包内·核心 |
| `rootTopic` | Topic | 必填。缺失时原版合成一个（警告 SYNTHESIZED_ROOT） | 包内·核心 |
| `relationships` | Relationship[] | 关系线，见 §4 | 包内·核心 |
| `title` | string | 画布名 | 包内·核心 |
| `topicOverlapping` | string | `"overlap"` 表示允许自由主题重叠；缺省为不允许 | 包内·核心 |
| `floatingTopicAutoColor` | string | `"follow-color-theme"` | 包内·核心 |
| `relationshipAutoColor` | string | `"follow-target-topic"` | 包内·核心 |
| `rootTopicZIndex` | number | 根主题层级 | 包内·核心 |
| `arrangeableLayerOrder` | string[] | 根主题、区域（zone）、自由主题的 id 按层序排列 | 包内·核心 |
| `topicPositioning` | string | `"free"`；模板里也有 `"fixed"` | 包内·核心、模板 |
| `topicNotesDisplay` | string | `"icon"`（默认）或 `"block"` | 包内·核心 |
| `topicTasksDisplay` | string | 默认 `"block"` | 包内·核心 |
| `topicTasksCreatorVisibility` | string | `"visible"` / `"hidden"`（默认 hidden） | 包内·核心 |
| `nonWorkingDaysSkipping` | string | `"skip"` 表示任务排期跳过非工作日 | 包内·核心 |
| `floatingTopicFlexible` | boolean | true 表示自由主题「灵活」模式 | 包内·核心 |
| `compactLayoutModeLevel` | string | `"First"` … `"Fifth"`，默认 `"Third"`。见 05 | 包内·核心 |
| `labelSortOrder` | string | `"auto"` 或手动 | 包内·核心 |
| `legend` | object | 见 §9 | 包内·核心 |
| `zones` | Zone[] | 见 §7 | 包内·核心 |
| `customMarkerGroups` | object[] | 见 §11.3 | 包内·核心 |
| `extensions` | Extension[] | 画布级扩展，见 §13 | 包内·核心 |
| `style` | `{id, properties}` | 画布样式（背景色等），键见 03 | 包内·核心 |
| `theme` | object | 主题（类别样式表），见 03 | 包内·核心 |

旧版转换产物里还可能有 `settings`（来自旧 sheet-settings），新反序列化器不读（包内·旧版；推断：重新保存后丢失）。

## 2. Topic（主题）

| 字段 | 类型 | 取值/说明 | 依据 |
|---|---|---|---|
| `id` | string | 唯一 id | 包内·核心 |
| `class` | string | 空格分隔的类名。原版写出时：根主题写 `"topic"`；带用户类（如 `importantTopic`、`minorTopic`、`expiredTopic`）时写入 | 包内·核心、模板（见到 `topic`、`importantTopic`） |
| `title` | string | 纯文本标题，可含换行 `\n` | 包内·核心 |
| `titleUnedited` | boolean | true 表示标题仍是默认占位文字（如「分支主题 1」），推断用于区分用户是否改过 | 包内·核心；用途为推断 |
| `attributedTitle` | object[] | 富文本标题，每段 `{text, <fo:* 样式键>...}`。只有一段、只有 text 且等于 title 时省略 | 包内·核心 |
| `notes` | object | 见 §10 | 包内·核心 |
| `notesDisplay` | string | `"icon"` / `"block"`，覆盖画布的 topicNotesDisplay | 包内·核心 |
| `labels` | string[] | 标签文字 | 包内·核心 |
| `image` | object | 见 §12 | 包内·核心 |
| `customWidth` | number | 用户手动拉宽后的文本宽度 | 包内·核心 |
| `href` | string | 链接，见 §11.1 | 包内·核心 |
| `markers` | `[{markerId}]` | 标记，见 §11.2 | 包内·核心 |
| `position` | `{x, y}` | 坐标。自由主题和拖动过的主分支有。见 05 | 包内·核心 |
| `branch` | string | `"folded"` 表示折叠；枚举里还有 `"unfolded"` | 包内·核心 |
| `structureClass` | string | 子树结构，见 §3 | 包内·核心 |
| `extensions` | Extension[] | 见 §13 | 包内·核心 |
| `children` | object | 见 §2.1 | 包内·核心 |
| `boundaries` | Boundary[] | 外框，见 §5 | 包内·核心 |
| `summaries` | Summary[] | 概要，见 §6 | 包内·核心 |
| `style` | `{id, properties}` | 主题自身样式，见 03 | 包内·核心 |

编号（numbering）不是独立字段，是 `org.xmind.ui.numbering` 扩展（§13）。旧版转换产物里的 `numbering` 对象、`width`、`comments` 新反序列化器不读（包内·旧版；推断：重新保存后丢失）。

### 2.1 children 分组

| 键 | 含义 | 依据 |
|---|---|---|
| `attached` | 普通子主题，顺序即显示顺序 | 包内·核心 |
| `detached` | 自由主题（只出现在根主题下，推断） | 包内·核心；位置限制为推断 |
| `summary` | 概要主题，由 `summaries[].topicId` 引用 | 包内·核心 |
| `callout` | 标注主题；原版**只读第一个元素** | 包内·核心 |

主题所属「类别」（用于样式和布局，包内·核心）：
- 根主题 = `centralTopic`；父为根的 attached = `mainTopic`；其余 attached = `subTopic`；
- detached = `floatingTopic`；summary = `summaryTopic`；callout = `calloutTopic`。
- 深度：根为 1，每深一层 +1。只有 subTopic 有层级类 `level<深度>`（从 `level3` 开始）。

### 2.2 折叠

`branch: "folded"` 时隐藏子树（attached；推断也隐藏 summary/boundary 等附属）。展开时原版删除该字段或写 `"unfolded"`（推断：多数情况下是删除）。

## 3. structureClass 全部取值

全部带前缀 `org.xmind.ui.`（包内·核心，结构注册表）。

| 类 | 取值 |
|---|---|
| 思维导图 | `map`、`map.clockwise`、`map.anticlockwise`、`map.unbalanced`、`map.unbalanced.symmetric`、`map.floating`、`map.floating.clockwise`、`map.floating.anticlockwise` |
| 逻辑图 | `logic.right`、`logic.left`；旧值 `logic-chart.right`、`logic-chart.left`（读取时等价，推断） |
| 树/括号 | `tree.right`、`tree.left`、`timeline.vertical`（两侧树）、`tree.branch-aligned.left`、`tree.branch-aligned.right`，以及自下而上变体 `tree.right.btt`、`tree.left.btt`、`timeline.vertical.btt`、`tree.branch-aligned.left.btt`、`tree.branch-aligned.right.btt` |
| 树形表格 | `treetable`（标题在左）、`treetable.toptitle`、`treetable.righttitle`、`treetable.bottomtitle` |
| 矩阵 | `spreadsheet`（按行）、`spreadsheet.column`（按列）；旧值 `structure.spreadsheet.row`、`structure.column.spreadsheet` |
| 时间线 | `timeline.horizontal`、`timeline.horizontal.rtl`、`timeline.horizontal.up`、`timeline.horizontal.down`、`timeline.sided.horizontal`、`timeline.sided.horizontal.rtl`、`timeline.through.vertical`、`timeline.through.vertical.btt`、`timeline.through.symmetric.vertical`、`timeline.through.symmetric.vertical.btt` |
| 鱼骨图 | `fishbone.leftHeaded`、`fishbone.rightHeaded`、带 `.top` / `.bottom` 的变体，以及 `fishbone.structure.*head.*bone` 形式的组合 ID（完整组合未逐一列举） |
| 组织结构图 | `org-chart.down`、`org-chart.up` |
| 括号图 | `brace.right`、`brace.left` |
| 网格 | `grid`、`grid.brainstorming.root` |
| 其他 | `ice-cream-pancake`（含义未查明） |

未写 structureClass 的主题继承父主题的结构（根主题缺省为 `map`，推断；画布级 skeleton 扩展也能按类别指定，见 §13）。

## 4. Relationship（关系线）

| 字段 | 类型 | 说明 | 依据 |
|---|---|---|---|
| `id` | string | | 包内·核心 |
| `class` | string | | 包内·核心 |
| `end1Id` / `end2Id` | string | 起点/终点，指向同一画布的主题或外框 id | 包内·核心 |
| `title` / `attributedTitle` | | 同主题 | 包内·核心 |
| `controlPoints` | object | 键 `"0"`、`"1"` 分别对应两端。值为 `{x, y}`（相对该端锚点的偏移）或 `{angle, amount}`（极坐标形式；模板常见 amount 0.33、angle 0.5236 即 30°） | 包内·核心、模板 |
| `lineEndPoints` | object | 键 `"0"`、`"1"`，用户拖过的线端点位置 | 包内·核心 |
| `flexibleControlPoints` | `{x,y}[]` | 「灵活」线形的折点 | 包内·核心 |
| `style` | `{id, properties}` | | 包内·核心 |

`{angle, amount}` 的精确含义（amount 是相对两端距离的比例、angle 相对两端连线的角度）属于推断。

## 5. Boundary（外框）

| 字段 | 类型 | 说明 | 依据 |
|---|---|---|---|
| `id`、`class`、`title`、`attributedTitle`、`style` | | | 包内·核心 |
| `range` | string | `"master"` = 框住整个父主题（含所有子主题）；`"(s,e)"` = 框住 attached 子主题下标 s 到 e（含两端，从 0 起） | 包内·核心、模板（见到 master 和 `(i,i)`） |

## 6. Summary（概要）

| 字段 | 类型 | 说明 | 依据 |
|---|---|---|---|
| `id`、`class`、`style` | | | 包内·核心 |
| `range` | string | `"(s,e)"`，attached 子主题下标，含两端 | 包内·核心、模板（`(0,1)`、`(0,0)`） |
| `topicId` | string | 对应 `children.summary` 里的概要主题 id | 包内·核心 |

## 7. Zone（区域，画布级）

| 字段 | 类型 | 说明 | 依据 |
|---|---|---|---|
| `id`、`class`、`title`、`attributedTitle`、`style` | | | 包内·核心 |
| `position` | `{x,y}` | | 包内·核心 |
| `size` | `{width,height}` | | 包内·核心 |
| `items` | string[] | 区域内的主题 id | 包内·核心 |
| `folded` | boolean | | 包内·核心 |
| `lockRatio` | boolean | | 包内·核心 |
| `autoFitContent` | boolean | | 包内·核心 |

## 8. Callout（标注）写出时的形状转换

标注主题的样式里，原版内部用 `shape-class`，写出时改名为 `callout-shape-class` 并换成标注形状 ID（读取时反向转换，包内·核心）：

| 内部 topicShape | 写出的 callout-shape-class |
|---|---|
| `org.xmind.topicShape.ellipse` | `org.xmind.calloutTopicShape.balloon.ellipse` |
| `org.xmind.topicShape.roundedRect` | `org.xmind.calloutTopicShape.balloon.roundedRect` |
| `org.xmind.topicShape.rect` | `org.xmind.calloutTopicShape.balloon.rectangle` |

## 9. legend（图例，画布级）

| 字段 | 类型 | 说明 | 依据 |
|---|---|---|---|
| `visibility` | string | `"visible"` / `"hidden"`（默认 hidden） | 包内·核心 |
| `position` | `{x,y}` | | 包内·核心 |
| `markers` | object | `{ "<markerId>": {name: "<用户命名>"} }`，写出时按 markerId 排序。空时应为 `{}`（数组会被修复功能改成对象） | 包内·核心 |

## 10. notes（备注）

| 字段 | 说明 | 依据 |
|---|---|---|
| `notes.plain.content` | 纯文本 | 包内·核心 |
| `notes.realHTML.content` | HTML 字符串（新版编辑器 Trix 产生） | 包内·核心、包内·备注 |

核心反序列化器**只认 plain 和 realHTML**（包内·核心）。备注显示时的回退顺序（包内·备注）：`realHTML.content` → `ops.ops`（Quill 增量格式，转换成 div 段落）→ `html.content.paragraphs`（旧结构）→ `plain.content`。

旧结构 `html.content.paragraphs`（包内·备注、包内·旧版）：段落数组，每个节点是以下之一：
- `{text, style?}`（空字符串 text 表示换行）；
- `{image: src, style?}`；
- `{spans:[...], style?, href?}`（有 href 时是链接）。
`style.properties` 里的键是 `fo:` 前缀：font-weight、font-family、font-style、font-size、color、text-align、text-bullet、text-transform、text-decoration、background-color、margin-left/right/top/bottom。

realHTML 允许的标签集合**未查明**。建议读取时 plain 一定写、realHTML 原样保存。

## 11. 链接、标记

### 11.1 href 写法

| 形式 | 含义 | 依据 |
|---|---|---|
| `xap:resources/<哈希>.<扩展名>` | 附件（资源在包内） | 包内·核心 |
| `xmind:#<topicId>` | 主题链接。链接到画布时指向目标画布根主题的 id | 包内·核心 |
| `file:...` | 本地文件/文件夹链接 | 包内·核心 |
| 其他（`http:`、`https:`、`mailto:` 等） | 网页链接 | 包内·核心 |

- 复制粘贴主题时原版会改写被复制范围内的 `xmind:#` 目标 id（包内·核心）。
- 新建画布时可自动在新旧主题之间建立双向 `xmind:#` 链接（包内·核心）。
- 若同时有 `org.xmind.ui.linkPreview` 扩展且 `kind:"map"`，界面显示为「导图链接」（包内·核心；推断是指向云端导图）。

### 11.2 markers

- 写法：`"markers":[{"markerId":"priority-1"}, ...]`（包内·核心、模板）。
- 同一分组内一个主题只能有一个标记（推断：分组带互斥属性，界面替换同组标记）。
- 内置 markerId 与分组：见 `03-样式与主题.md` 附录 A。

### 11.3 自定义标记 customMarkerGroups（画布级）

`[{id, markers:[{id, name, resource:"xap:resources/..."}]}]`。原版只写出被文档实际使用的自定义标记（包内·核心）。主题里引用写 `{markerId: <自定义标记 id>}`（推断）。

## 12. image

| 字段 | 类型 | 说明 | 依据 |
|---|---|---|---|
| `src` | string | `xap:resources/...`，也可能是 `http(s)` 地址（旧版转换时保留） | 包内·核心、包内·旧版 |
| `width` / `height` | number | 显示尺寸 | 包内·核心 |
| `align` | string | `top`、`left`、`right`、`bottom`（图片相对文字的位置） | 包内·核心 |
| `lockRatio` | boolean | | 包内·核心 |
| `borderColor` | string | 颜色 | 包内·核心 |
| `borderWidth` | number | | 包内·核心 |
| `shadowVisible` | boolean | | 包内·核心 |
| `opacity` | number | | 包内·核心 |
| `isMathJaxImage` | boolean | 公式渲染出的图片 | 包内·核心 |

## 13. extensions

结构：`{provider: string, content: <任意>, resourceRefs?: string[]}`（包内·核心）。读取时 content 里只保留 string/number/boolean/对象/数组，`null` 被丢弃（包内·核心）。

| provider | 层级 | content 结构 | 依据 |
|---|---|---|---|
| `org.xmind.ui.audionotes` | 主题 | 录音备注，音频在 `resourceRefs[0]`（xap 路径） | 包内·核心 |
| `org.xmind.ui.mathJax` | 主题 | `{content: <LaTeX 字符串>}`；渲染结果放在 image（isMathJaxImage） | 包内·核心 |
| `org.xmind.ui.webVideo` | 主题 | `{url, thumbnail, embedUrl}` | 包内·核心 |
| `org.xmind.ui.spreadsheet` | 主题（矩阵根） | 嵌套 name/content 列表：`[{name:"columns", content:[{name:"column", content:"标签A,标签B"}, {name:"leading-column", content:"..."}]}]`。标签用英文或中文逗号分隔 | 包内·核心、模板（3 次） |
| `org.xmind.ui.grid` | 主题 | 网格结构相关，content **未细查** | 包内·核心 |
| `org.xmind.ui.skeleton.structure.style` | 画布 | `{centralTopic: <结构ID>, mainTopic: ..., subTopic: ...}`，值是 structureClass 字符串，按类别指定默认结构 | 包内·核心、模板（28 次） |
| `org.xmind.ui.numbering` | 主题 | `{pattern, tiered, fixedIndex}`，pattern ∈ `numeral-arabic`、`numeral-roman`、`alphabet-uppercase`、`alphabet-lowercase`；tiered 布尔（拼接上级编号）；fixedIndex 数字（从此主题起重新计数）。算法见 05 | 包内·核心、模板（31 次） |
| `org.xmind.ui.task` | 主题 | 见 §13.1 | 包内·核心、模板（53 次，status todo） |
| `org.xmind.ui.linkPreview` | 主题 | 见 §13.2 | 包内·核心 |
| `org.xmind.ui.extended-style` | 画布/主题 | 画布级：按类别（`levelN` 或类别名）分组的属性；主题级：直接是属性。键见 03 §6 | 包内·核心 |
| `org.xmind.ui.working-day-settings` | 画布 | 见 §13.3 | 包内·核心 |
| `org.xmind.ui.watermark` | 画布 | `{kind:"text"/"image", text, fontFamily, fontSize, fontWeight, color, src, imageWidth, imageHeight, imageScale, opacity, rotationDegrees, density:"sparse"/"normal"/"dense"}` | 包内·核心 |
| `org.xmind.ui.background-texture` | 画布 | `{style:"grid"/"dots", color, opacity, density}`；间距：grid 稀疏 24/普通 16/密集 10，dots 30/22/9 | 包内·核心 |
| `org.xmind.ui.map.unbalanced` | 主题（根） | `[{name:"right-number", content:"<数字字符串>"}]`，右侧放几个主分支。`-1` 的含义未查明（推断：自动） | 包内·核心、模板（7 次） |
| `org.xmind.ui.taskInfo` | ? | 只在字符串中见到，结构未知（推断：旧版任务信息） | 包内·核心 |

### 13.1 task

| 字段 | 说明 |
|---|---|
| `status` | `"todo"` / `"done"` |
| `progress` | 0–1 |
| `start` / `due` / `duration` | 毫秒（时间戳和时长）。三者可互相补算，缺省时长 1 天 |
| `priority` | 0–9 |
| `lockDuration` | 布尔 |
| `creator` | 字符串 |
| `assignees` | 数组 |
| `dependencies` | `[{type:"FS", id}]`，id 为前置任务的主题 id |

规则（包内·核心）：既没有 status 也没有 progress 的视为无效任务。显示形态：有 progress 为「计划任务」；没有带任务的子主题为「待办复选框」；否则为「带进度的待办」（由子任务汇总，推断）。

### 13.2 linkPreview

`{mode:"embed"/"preview", private, title, description, siteName, imageUrl, faviconUrl, embedMediaKind:"video"/"non-video", embedInteractionMode:"direct", embedWidth, embedHeight, kind, fileId, spaceId}`。embed 宽高范围 100–1920，默认 480×271。imageUrl 可以是 xap 引用或 base64 data URI（有大小上限，数值未查）。`kind:"map"` 表示链接到导图（包内·核心）。

### 13.3 working-day-settings

`{id, name, defaultWorkingDays:[1..7], rules:[{id, name, type:"WORKING_DAY"/"NON_WORKING_DAY", frequency:"NONE"/"DAILY"/"WEEKLY"/"MONTHLY_BY_DATE"/"MONTHLY_BY_WEEKDAY"/"YEARLY", selectedDates:["YYYY-MM-DD"], interval(≥1), effectiveRange:{start,end}}], effectiveRange}`。星期 1–7 的起点（周一还是周日）**未查明**（包内·核心）。

## 14. 任务清单里点名、但包内没找到或不独立存在的项

| 项 | 结论 | 依据 |
|---|---|---|
| comments（评论） | 新格式 content.json 里没有对应字段；只在旧版 comments.xml 转换时出现，新反序列化器不读 | 包内·核心、包内·旧版 |
| audio | 即 `org.xmind.ui.audionotes` 扩展 | 包内·核心 |
| math | 即 `org.xmind.ui.mathJax` 扩展 + image.isMathJaxImage | 包内·核心 |
| code block（代码块） | **包内没有找到**相关字段或扩展。推断：若存在只可能在 realHTML 备注里以 HTML 表示 | 包内（未找到） |
| 多分支颜色 | 不是主题字段，是画布 theme 的 `map` 类别里的 `multi-line-colors` 与 `color-list`，见 03 | 包内·核心 |
| 「重要」等级 | 通过 topic.class 加 `importantTopic`（界面「非常重要」）、`minorTopic`（「重要」）、`expiredTopic`（删除线） | 包内·核心 |

## 15. 一个最小合法 content.json（自写示意）

```
[{"id":"S1","class":"sheet","title":"画布 1",
  "rootTopic":{"id":"T0","class":"topic","title":"中心主题",
    "structureClass":"org.xmind.ui.map.unbalanced",
    "children":{"attached":[{"id":"T1","title":"分支 1"}]}},
  "theme":{}}]
```

推断这样就能被原版打开（核心反序列化只强制 rootTopic）；没有原版实测。

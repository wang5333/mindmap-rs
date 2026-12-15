# 功能对照清单

> 本文件由 `cargo xtask parity` 生成，不要手改。数字只随代码、测试和真机验收变化。

清单共 **134** 项，其中 103 项是引擎命令和布局结构，可以无界面实现和测试；其余 31 项要等桌面窗口、系统集成或联网服务。

| 口径 | 进度 | 说明 |
|---|---|---|
| 已接通 | 22 / 103 | 命令或结构已经存在。**只说明能调用，不说明行为和原版一致。** |
| 有测试 | 22 / 103 | 有自动测试用到。测试覆盖的是我们自己定义的行为。 |
| 原版实测通过（Mac） | 0 / 94 | 取自 [验收表](acceptance.md)，需要真机和原版。 |
| 原版实测通过（Windows） | 0 / 94 | 同上。 |

清单是按验收表拆出来的，还没有对照原版的菜单、右键菜单和快捷键逐项盘点，实际项数会比现在多。

## 按阶段

| 阶段 | 项数 | 已接通 | 有测试 | 待桌面端或服务 |
|---|---:|---:|---:|---:|
| R1 | 26 | 17 | 17 | 6 |
| R2 | 52 | 4 | 4 | 9 |
| R3 | 30 | 1 | 1 | 5 |
| R4 | 14 | 0 | 0 | 2 |
| R5 | 12 | 0 | 0 | 9 |

## 按分组

| 分组 | 项数 | 已接通 | 有测试 | 待桌面端或服务 |
|---|---:|---:|---:|---:|
| 文件 | 17 | 4 | 4 | 3 |
| 编辑 | 11 | 4 | 4 | 1 |
| 主题 | 16 | 7 | 7 | 3 |
| 插入 | 19 | 0 | 0 | 1 |
| 结构 | 12 | 2 | 2 | 0 |
| 样式 | 10 | 0 | 0 | 1 |
| 视图 | 11 | 1 | 1 | 10 |
| 画布 | 5 | 3 | 3 | 0 |
| 导入导出 | 14 | 1 | 1 | 1 |
| 项目与演讲 | 7 | 0 | 0 | 2 |
| 协作 | 7 | 0 | 0 | 7 |
| AI 与自动化 | 5 | 0 | 0 | 2 |

## 明细

状态：`有测试` 已接通且有测试　`已接通` 能调用但没有测试　`未做`　`待窗口` `待系统` `待服务` 无界面阶段做不了

### 文件

| 状态 | 功能 | 命令 | 验收 | 阶段 |
|---|---|---|---|---|
| 有测试 | 新建 | `file.new` | F07 | R1 |
| 有测试 | 打开（未知内容只读保护） | `file.open` | F01 F05 F13 | R1 |
| 有测试 | 保存（外部改动检查） | `file.save` | F07 F09 | R1 |
| 有测试 | 另存为 | `file.saveAs` | F07 | R1 |
| 未做 | 崩溃后恢复未保存的修改 | `file.recover` | F08 | R1 |
| 待窗口 | 最近打开 | `file.openRecent` | F11 | R2 |
| 待系统 | 文件关联与拖入打开 | `file.associate` | F11 | R2 |
| 未做 | 外部改动后比较或重新载入 | `file.reload` | F09 | R2 |
| 未做 | 早期 JSON 文件 | `file.open.earlyJson` | F03 | R2 |
| 未做 | 26.02 之后带区域的新结构文件 | `file.open.zones` | F02 | R3 |
| 未做 | 迁移 XMind 8 及旧 XML 文件 | `file.migrate.legacyXml` | F04 | R3 |
| 未做 | 合并文档 | `file.merge` | F10 | R3 |
| 未做 | 另存单张画布或分支 | `file.split` | F10 | R3 |
| 未做 | 打开有密码的文件 | `file.password.open` | F06 | R4 |
| 未做 | 设置、更改和解除密码 | `file.password.set` | F06 | R4 |
| 未做 | 交付前检查 | `file.preflight` | F15 | R4 |
| 待系统 | 分页打印 | `file.print` | P12 | R4 |

### 编辑

| 状态 | 功能 | 命令 | 验收 | 阶段 |
|---|---|---|---|---|
| 有测试 | 撤销 | `edit.undo` | E03 | R1 |
| 有测试 | 重做 | `edit.redo` | E03 | R1 |
| 未做 | 剪切 | `edit.cut` | E04 | R2 |
| 未做 | 复制 | `edit.copy` | E04 | R2 |
| 未做 | 粘贴 | `edit.paste` | E04 | R2 |
| 未做 | 重复 | `edit.duplicate` | E04 | R2 |
| 待窗口 | 框选与多选 | `edit.select.box` | E04 | R2 |
| 有测试 | 查找 | `doc.search` | E06 | R2 |
| 未做 | 替换 | `edit.replace` | E06 | R2 |
| 未做 | 按标签、标记、任务过滤 | `edit.filter` | E06 | R2 |
| 有测试 | 文档信息与主题计数 | `doc.stats` | E06 | R2 |

### 主题

| 状态 | 功能 | 命令 | 验收 | 阶段 |
|---|---|---|---|---|
| 有测试 | 插入子主题（Tab） | `topic.addChild` | E01 | R1 |
| 有测试 | 插入同级主题（Enter） | `topic.addSibling` | E01 | R1 |
| 有测试 | 修改标题 | `topic.setTitle` | E01 | R1 |
| 有测试 | 删除主题 | `topic.delete` | E08 | R1 |
| 有测试 | 移动主题、改变层级和顺序 | `topic.move` | E03 | R1 |
| 有测试 | 折叠与展开 | `topic.setFolded` | E05 | R1 |
| 待窗口 | 画布内文字编辑与中文输入法 | `topic.editInline` | E02 | R1 |
| 待窗口 | 拖放分支（显示插入位置） | `topic.drag` | E03 | R1 |
| 待窗口 | 方向键导航 | `topic.navigate` | E01 | R1 |
| 未做 | 插入父主题 | `topic.addParent` | E08 | R2 |
| 未做 | 删除主题并保留子主题 | `topic.deleteKeepChildren` | E08 | R2 |
| 未做 | 提升级别 | `topic.promote` | E08 | R2 |
| 未做 | 分离为自由主题 | `topic.float` | E08 | R2 |
| 未做 | 合并主题 | `topic.merge` | E08 | R2 |
| 未做 | 排序子主题 | `topic.sort` | E08 | R2 |
| 有测试 | 主题详情（供脚本和 Agent 查询） | `topic.get` | A04 | R1 |

### 插入

| 状态 | 功能 | 命令 | 验收 | 阶段 |
|---|---|---|---|---|
| 未做 | 自由主题与对齐 | `insert.floating` | E09 | R2 |
| 未做 | 关系线 | `insert.relationship` | E10 | R2 |
| 未做 | 外框 | `insert.boundary` | E11 | R2 |
| 未做 | 概要 | `insert.summary` | E11 | R2 |
| 未做 | 标注 | `insert.callout` | E12 | R2 |
| 未做 | 标签 | `insert.label` | E12 | R2 |
| 未做 | 标记与优先级 | `insert.marker` | E12 | R2 |
| 未做 | 自动编号 | `insert.numbering` | E12 | R2 |
| 未做 | 备注 | `insert.note` | E14 | R2 |
| 未做 | 行内样式、列表与链接 | `insert.richText` | E14 | R2 |
| 未做 | 图片 | `insert.image` | E15 | R2 |
| 未做 | 附件 | `insert.attachment` | E15 | R2 |
| 未做 | 主题链接与画布链接 | `insert.link.topic` | E16 | R2 |
| 未做 | 网页、本地文件和文件夹链接 | `insert.link.external` | E16 | R2 |
| 未做 | 待办与计划任务 | `insert.task` | P01 | R2 |
| 未做 | 区域 Zone | `insert.zone` | E13 | R3 |
| 未做 | 公式 | `insert.equation` | E17 | R3 |
| 待系统 | 语音备注 | `insert.audioNote` | E17 | R3 |
| 未做 | 网址预览卡片 | `insert.webCard` | E18 | R3 |

### 结构

| 状态 | 功能 | 命令 | 验收 | 阶段 |
|---|---|---|---|---|
| 有测试 | 思维导图 | `structure.mindMap` | L01 | R1 |
| 有测试 | 逻辑图（向右） | `structure.logic.right` | L02 | R2 |
| 未做 | 逻辑图（向左） | `structure.logic.left` | L02 | R2 |
| 未做 | 组织结构图 | `structure.orgChart` | L04 | R2 |
| 未做 | 括号图 | `structure.brace` | L03 | R3 |
| 未做 | 树形图 | `structure.tree` | L05 | R3 |
| 未做 | 时间轴 | `structure.timeline` | L06 | R3 |
| 未做 | 鱼骨图 | `structure.fishbone` | L07 | R3 |
| 未做 | 树型表格 | `structure.treeTable` | L08 | R3 |
| 未做 | 矩阵 | `structure.matrix` | L09 | R3 |
| 未做 | 网格 | `structure.grid` | L10 | R3 |
| 未做 | 切换结构（含子树混用） | `structure.set` | L11 | R2 |

### 样式

| 状态 | 功能 | 命令 | 验收 | 阶段 |
|---|---|---|---|---|
| 未做 | 字体、字号、颜色、粗体 | `style.text` | L12 | R2 |
| 未做 | 节点形状与边框 | `style.shape` | L12 | R2 |
| 未做 | 连线样式与分支配色 | `style.line` | L12 | R2 |
| 未做 | 背景与点阵 | `style.background` | L12 | R2 |
| 待窗口 | 深浅色外观 | `style.appearance` | Q03 | R2 |
| 未做 | 应用主题与配色 | `style.theme.apply` | L13 | R3 |
| 未做 | 自定义主题、导入导出 | `style.theme.custom` | L13 | R3 |
| 未做 | 样式刷与更新同类样式 | `style.copy` | L13 | R3 |
| 未做 | 模板 | `style.template` | L13 | R3 |
| 未做 | 分支间距、主题宽度与手动位置 | `style.spacing` | L14 | R3 |

### 视图

| 状态 | 功能 | 命令 | 验收 | 阶段 |
|---|---|---|---|---|
| 待窗口 | 滚轮与触控板缩放 | `view.zoom` | E05 | R1 |
| 待窗口 | 平移画布 | `view.pan` | E05 | R1 |
| 待窗口 | 适应屏幕与定位当前主题 | `view.fit` | E05 | R1 |
| 有测试 | 大纲（读取） | `doc.outline` | L15 | R2 |
| 待窗口 | 大纲视图内编辑 | `view.outline` | L15 | R2 |
| 待窗口 | 只看分支 | `view.branchOnly` | E06 | R2 |
| 待窗口 | 格式侧栏与浮动工具条 | `view.panels` | L17 | R2 |
| 待窗口 | 命令搜索 | `view.commandSearch` | L17 | R2 |
| 待窗口 | 快捷键与重绑定 | `view.shortcuts` | Q03 | R2 |
| 待窗口 | 专注模式 | `view.zen` | L16 | R3 |
| 待窗口 | 快速录入 | `view.quickEntry` | L16 | R3 |

### 画布

| 状态 | 功能 | 命令 | 验收 | 阶段 |
|---|---|---|---|---|
| 有测试 | 新建画布 | `sheet.add` | E07 | R1 |
| 有测试 | 重命名画布 | `sheet.rename` | E07 | R1 |
| 有测试 | 删除画布 | `sheet.remove` | E07 | R1 |
| 未做 | 调整画布顺序 | `sheet.reorder` | E07 | R1 |
| 未做 | 复制画布 | `sheet.duplicate` | E07 | R2 |

### 导入导出

| 状态 | 功能 | 命令 | 验收 | 阶段 |
|---|---|---|---|---|
| 未做 | 导出 PNG | `file.export.png` | P09 | R1 |
| 有测试 | 导出 SVG | `file.export.svg` | P10 | R3 |
| 未做 | 导出矢量 PDF | `file.export.pdf` | P10 | R3 |
| 未做 | 导出 JPEG | `file.export.jpeg` | P10 | R3 |
| 待窗口 | 图示快照 | `file.export.snapshot` | P11 | R3 |
| 未做 | 导出 Markdown | `file.export.markdown` | P13 | R2 |
| 未做 | 导入 Markdown | `file.import.markdown` | P13 | R2 |
| 未做 | OPML 导入导出 | `file.exchange.opml` | P14 | R3 |
| 未做 | TextBundle 与纯文本 | `file.exchange.text` | P14 | R3 |
| 未做 | 导出 Word | `file.export.docx` | P15 | R4 |
| 未做 | 导出 Excel | `file.export.xlsx` | P15 | R4 |
| 未做 | 导出 PowerPoint | `file.export.pptx` | P15 | R4 |
| 未做 | 导入 Word | `file.import.docx` | P15 | R4 |
| 未做 | 导入其他导图软件的文件 | `file.import.otherMaps` | P16 | R4 |

### 项目与演讲

| 状态 | 功能 | 命令 | 验收 | 阶段 |
|---|---|---|---|---|
| 未做 | 工作日历 | `task.calendar` | P02 | R4 |
| 待窗口 | 甘特图 | `task.gantt` | P03 | R4 |
| 未做 | 任务依赖 | `task.dependency` | P04 | R4 |
| 未做 | 导出任务（CSV、XLSX、ICS） | `task.export` | P05 | R4 |
| 未做 | 自动分镜与排序 | `pitch.generate` | P06 | R3 |
| 待窗口 | 演讲者视图 | `pitch.present` | P07 | R3 |
| 未做 | 演讲导出 PPTX | `pitch.export` | P08 | R4 |

### 协作

| 状态 | 功能 | 命令 | 验收 | 阶段 |
|---|---|---|---|---|
| 待服务 | 私有空间 | `sync.space` | C01 | R5 |
| 待服务 | 设备同步与历史版本 | `sync.device` | C02 | R5 |
| 待服务 | 实时协作编辑 | `collab.realtime` | C03 | R5 |
| 待服务 | 批注、提及与跟随 | `collab.comment` | C04 | R5 |
| 待服务 | 分享链接与公开展示 | `share.link` | C05 | R5 |
| 待服务 | 团队与权限管理 | `team.manage` | C06 | R5 |
| 待服务 | 旧工作区迁移 | `team.migrate` | C07 | R5 |

### AI 与自动化

| 状态 | 功能 | 命令 | 验收 | 阶段 |
|---|---|---|---|---|
| 待窗口 | 模型与隐私设置 | `ai.settings` | A01 | R5 |
| 未做 | 从资料生成导图 | `ai.generate` | A02 | R5 |
| 未做 | 选区 Agent（预览、部分接受、撤销） | `ai.agent` | A03 | R5 |
| 未做 | MCP 服务 | `agent.mcp` | A04 | R5 |
| 待服务 | 外部集成 | `agent.integrations` | A05 | R5 |

## 不对应具体命令的验收项

这 17 项是质量、发行和原厂核验要求，靠真机验收，不计入上面的进度。

- F12　大附件与异常文件
- F14　复杂文档往返
- Q01　安装启动
- Q02　高分屏与多屏
- Q04　无障碍
- Q05　国际化
- Q06　安装与更新
- Q07　性能记录
- Q08　大图交互
- Q09　极限文档
- Q10　长时间稳定
- Q11　使用演练
- Q12　团队演练
- Q13　依赖证据
- Q14　可维护发行
- X01　账户与历史链接
- X02　内容兼容

# 原版行为对照

> 本文件由 `cargo xtask conform` 生成，不要手改。用例在 `conformance/cases/`，写法见 [conformance/README.md](../conformance/README.md)。

每个用例写的是「原版 Xmind 做完这个操作之后文档是什么样」，依据是[原版实测记录](observed/README.md)。这里用我们自己的命令重做一遍，逐条比对。

**「一致」只说明和别人测到的原版记录对得上，不等于[验收表](acceptance.md)里的「原版实测通过」。**后者要我们自己在原版上验证。

| 结果 | 用例数 | 含义 |
|---|---:|---|
| 一致 | 31 | 步骤都能执行，预期全部成立 |
| 不一致 | 0 | 命令都在，结果和原版记录不同，或命令拒绝执行 |
| 未接通 | 3 | 用到的命令还没有登记 |
| 合计 | 34 | 其中 31 个已锁定，退步会让总检查失败 |

可信度一栏：A 是命令前后文档差分得出的；B 是冒烟测试看到的（只知道主题数、标题、撤销）；D 是界面探针；「量」是直接量到的数值。来源一栏指向实测记录里的章节。

## 增加、删除、复制、移动主题

用例文件：`conformance/cases/01-增删主题.json`

| 用例 | 做什么 | 原版命令 | 可信度 | 结果 | 差在哪 | 来源 |
|---|---|---|---|---|---|---|
| `edit.cut.first` | 剪切首个分支，撤销一步恢复 | `cut` | B | 一致（已锁定） | 备注：选中第二个分支由桌面测试覆盖。第五节第 22 条所述粘贴来源待复测。 | observed/01 第二节 cut |
| `addChild.defaultTitle` | 给分支主题插入子主题，不给标题 | `editor.addSubTopic` | B | 一致（已锁定） | 备注：默认标题是中文界面下的值 | observed/01 第二节 |
| `addSibling.after` | 在分支主题之后插入同级主题，不给标题 | `editor.addTopic` | B | 一致（已锁定） | 备注：默认标题是中文界面下的值；编号 5 是「中心主题下第 5 个分支」 | observed/01 第二节 |
| `addSibling.before` | 在分支主题之前插入同级主题，不给标题 | `editor.addTopicBefore` | B | 一致（已锁定） |  | observed/01 第二节 |
| `addParent.leaf` | 给叶子主题插入上级主题 | `editor.addParentTopic` | A | 一致（已锁定） | 备注：新主题占原主题的位置，原主题成为它唯一的子主题。新主题的默认标题记录里有矛盾，这里不核对 | observed/01 §1.1 和第五节第 1 条 |
| `duplicate.branch` | 复制一个分支主题 | `duplicate` | B | 一致（已锁定） |  | observed/01 第二节 |
| `delete.branch` | 删除一个分支主题 | `delete` | B | 一致（已锁定） |  | observed/01 第二节 |
| `deleteSingleTopic.leaf` | 对没有子主题的分支用「删除单个主题」 | `deleteSingleTopic` | B | 一致（已锁定） | 备注：有子主题时子主题去哪，记录里没有测 | observed/01 第二节 |
| `clearText.branch` | 清空一个分支主题的文本 | `editor.clearText` | B | 一致（已锁定） | 备注：主题还在，只是标题空了 | observed/01 第二节 |
| `moveDown.first` | 把第一个分支和下一个同级主题交换 | `editor.exchangeSiblingTopicDown` | B | 一致（已锁定） |  | observed/01 第二节 |

## 外框、标注

用例文件：`conformance/cases/02-外框与标注.json`

| 用例 | 做什么 | 原版命令 | 可信度 | 结果 | 差在哪 | 来源 |
|---|---|---|---|---|---|---|
| `boundary.add.leaf` | 选中一个没有子主题的分支，插入外框 | `editor.addBoundary` | A | 未接通 | 没有命令 boundary.add。备注：外框记在父主题上，范围是被选主题在同级里的序号。命令还没做，参数名是暂定的 | observed/01 §1.2 |
| `boundary.add.withChildren` | 选中一个有两个子主题的分支，插入外框 | `editor.addBoundary` | A | 未接通 | 没有命令 boundary.add。备注：外框同样记在父主题上，不是记在被选主题自己身上 | observed/01 第五节第 7 条 |
| `boundary.add.root` | 选中中心主题，插入外框 | `editor.addBoundary` | A | 未接通 | 没有命令 boundary.add。备注：中心主题没有父主题，原版什么都不做 | observed/01 §1.2 |
| `callout.add.branch` | 给一个分支主题插入标注 | `editor.addCallout` | A | 一致（已锁定） | 备注：标注默认标题是中文界面下的值。未核对选区。 | observed/01 §1.2、observed/03 §4 |
| `callout.add.multiple` | 同时选中两个分支，各生成一个带默认标题的标注 | `editor.addCallout` | A | 一致（已锁定） | 备注：默认标题取中文界面下的值。只核对文档，未核对选区。 | observed/01 §1.2、§5.1，observed/03 §4 |

## 概要

用例文件：`conformance/cases/04-概要.json`

| 用例 | 做什么 | 原版命令 | 可信度 | 结果 | 差在哪 | 来源 |
|---|---|---|---|---|---|---|
| `topic.addSummary.default` | 给有子主题的中心主题插入概要 | `editor.addSummary` | B | 一致（已锁定） | 备注：只核对记录里明确的：某个主题的 summaries 多一项，topicId 指向新建的概要主题，默认标题「概要」、titleUnedited 为 true。范围数值和选区变化未核对（记录前后矛盾，见 observed/01 第五节）。 | observed/01 §1.2 |

## 减小字体

用例文件：`conformance/cases/fontSizeDown.json`

| 用例 | 做什么 | 原版命令 | 可信度 | 结果 | 差在哪 | 来源 |
|---|---|---|---|---|---|---|
| `text.fontSizeDown.main` | 减小字体后保留全部标题，一步撤销 | `editor.decreaseFontSize` | B | 一致（已锁定） | 备注：实测没有记录字号步长。选区与序列化长度未对照。 | observed/01 §二 |

## 加大字体

用例文件：`conformance/cases/fontSizeUp.json`

| 用例 | 做什么 | 原版命令 | 可信度 | 结果 | 差在哪 | 来源 |
|---|---|---|---|---|---|---|
| `text.fontSizeUp.main` | 加大字体后保留全部标题，一步撤销 | `editor.increaseFontSize` | B | 一致（已锁定） | 备注：实测没有记录字号步长。选区与序列化长度未对照。 | observed/01 §二 |

## 视图与交互

用例文件：`conformance/cases/selection.json`

| 用例 | 做什么 | 原版命令 | 可信度 | 结果 | 差在哪 | 来源 |
|---|---|---|---|---|---|---|
| `select.all.default5` | 全选中心主题和四个分支 | `selectAll` | D | 一致（已锁定） | 备注：只比较返回的选区大小。连续派发的其他选择命令没有可靠的差分。 | observed/01 §三 |

## 编辑器标签页

用例文件：`conformance/cases/tabs.json`

| 用例 | 做什么 | 原版命令 | 可信度 | 结果 | 差在哪 | 来源 |
|---|---|---|---|---|---|---|
| `file.newTab.untitled` | 增加一个未命名的编辑器标签页 | `frame.addNewTab` | D | 一致（已锁定） | 备注：仅核对增加未命名页。窗口尺寸与界面文字未验证。 | observed/01 §三 |
| `window.nextTab.switch` | 新建标签页后切换到另一页 | `frame.nextTab` | D | 一致（已锁定） | 备注：两页场景仅核对发生切换。界面文字、单页和多页顺序待复测。 | observed/01 §三 |
| `window.prevTab.return` | 切换到另一页后再切回新建页 | `frame.previousTab` | D | 一致（已锁定） | 备注：仅核对两页往返。界面文字、单页和多页顺序待复测。 | observed/01 §三 |

## 视图与交互

用例文件：`conformance/cases/view.json`

| 用例 | 做什么 | 原版命令 | 可信度 | 结果 | 差在哪 | 来源 |
|---|---|---|---|---|---|---|
| `tools.keyAssist.open` | 打开快捷键助手不改变文档 | `keyAssist` | D | 一致（已锁定） | 备注：仅核对文档未变化。窗口形态和交互另行复测。 | observed/01 §1.8、§5.1 窗口组 |
| `app.preferences.open` | 打开偏好设置不改变文档 | `preferences` | D | 一致（已锁定） | 备注：仅核对文档未变化。窗口形态和交互另行复测。 | observed/01 §1.8、§5.1 窗口组 |
| `view.markerPanel.open` | 打开标记面板 | `workbench.toggleMarkerPanel` | D | 一致（已锁定） | 备注：仅核对出现标记面板对应的视图状态。连续派发未复位，开关、编辑和撤销细节待独立复测。 | observed/01 §三、§五第 18 条 |
| `view.fullScreen.enter` | 进入窗口全屏不改变文档 | `toggleFullScreen` | D | 一致（已锁定） | 备注：仅核对首次派发的文档差分。窗口尺寸及恢复见 03-界面探针.md，未验证。 | observed/01 §1.8 窗口与文件 |
| `view.zoomIn.step` | 从原始大小放大到 120% | `editor.zoomIn` | D | 一致（已锁定） |  | observed/01 §三 |
| `view.zoomOut.step` | 从 120% 缩回原始大小 | `editor.zoomOut` | D | 一致（已锁定） |  | observed/01 §三 |
| `view.actualSize.reset` | 从约 314% 恢复到原始大小 | `editor.resetZoom` | D | 一致（已锁定） | 备注：用输入比例重建近似起点，只比较复位结果。 | observed/01 §三 |
| `view.navPanel.topic.open` | 打开树形主题导航 | `workbench.toggleTopicNavigationPanel` | D | 一致（已锁定） | 备注：只核对主题导航出现，首项内容另由桌面测试检查。 | observed/01 §三 |
| `view.navPanel.notes.empty` | 空文档打开笔记导航后没有笔记 | `workbench.toggleNoteNavigationPanel` | D | 一致（已锁定） | 备注：只核对空状态，不推断其他画布的查找范围。 | observed/01 §三 |
| `view.navPanel.markers.empty` | 打开标记与标签导航后显示空状态 | `workbench.toggleLabelAndMarkerNavigationPanel` | D | 一致（已锁定） | 备注：三个导航页签另用桌面测试核对。 | observed/01 §三 |
| `view.formatPanel.style.open` | 展开主题样式面板 | `workbench.toggleTopicPanel` | D | 一致（已锁定） | 备注：只取颜色与形状控件出现的正向记录，未使用 toggleFormatPanel 的连续派发结果。 | observed/01 §三 |
| `view.outliner.show` | 进入大纲视图 | `workbench.outlineMode` | D | 一致（已锁定） | 备注：仅核对出现大纲模式，标题编辑由桌面测。 | observed/01 §三 |

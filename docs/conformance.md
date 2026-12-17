# 原版行为对照

> 本文件由 `cargo xtask conform` 生成，不要手改。用例在 `conformance/cases/`，写法见 [conformance/README.md](../conformance/README.md)。

每个用例写的是「原版 Xmind 做完这个操作之后文档是什么样」，依据是[原版实测记录](observed/README.md)。这里用我们自己的命令重做一遍，逐条比对。

**「一致」只说明和别人测到的原版记录对得上，不等于[验收表](acceptance.md)里的「原版实测通过」。**后者要我们自己在原版上验证。

| 结果 | 用例数 | 含义 |
|---|---:|---|
| 一致 | 6 | 步骤都能执行，预期全部成立 |
| 不一致 | 3 | 命令都在，结果和原版记录不同，或命令拒绝执行 |
| 未接通 | 4 | 用到的命令还没有登记 |
| 合计 | 13 | 其中 6 个已锁定，退步会让总检查失败 |

可信度一栏：A 是命令前后文档差分得出的；B 是冒烟测试看到的（只知道主题数、标题、撤销）；D 是界面探针；「量」是直接量到的数值。来源一栏指向实测记录里的章节。

## 增加、删除、复制、移动主题

用例文件：`conformance/cases/01-增删主题.json`

| 用例 | 做什么 | 原版命令 | 可信度 | 结果 | 差在哪 | 来源 |
|---|---|---|---|---|---|---|
| `addChild.defaultTitle` | 给分支主题插入子主题，不给标题 | `editor.addSubTopic` | B | 不一致 | 大纲不同。原版：Central Topic /   Main Topic 1 /     细分主题 1 /   Main Topic 2 /   Main Topic 3 /   Main Topic 4；我们：Central Topic /   Main Topic 1 /      /   Main Topic 2 /   Main Topic 3 /   Main Topic 4。备注：默认标题是中文界面下的值 | observed/01 第二节 |
| `addSibling.after` | 在分支主题之后插入同级主题，不给标题 | `editor.addTopic` | B | 不一致 | 大纲不同。原版：Central Topic /   Main Topic 1 /   分支主题 5 /   Main Topic 2 /   Main Topic 3 /   Main Topic 4；我们：Central Topic /   Main Topic 1 /    /   Main Topic 2 /   Main Topic 3 /   Main Topic 4。备注：默认标题是中文界面下的值；编号 5 是「中心主题下第 5 个分支」 | observed/01 第二节 |
| `addSibling.before` | 在分支主题之前插入同级主题，不给标题 | `editor.addTopicBefore` | B | 不一致 | 大纲不同。原版：Central Topic /   分支主题 5 /   Main Topic 1 /   Main Topic 2 /   Main Topic 3 /   Main Topic 4；我们：Central Topic /    /   Main Topic 1 /   Main Topic 2 /   Main Topic 3 /   Main Topic 4 | observed/01 第二节 |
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
| `callout.add.branch` | 给一个分支主题插入标注 | `editor.addCallout` | A | 未接通 | 没有命令 topic.addCallout。备注：标注默认标题是中文界面下的值。命令还没做，参数名是暂定的 | observed/01 §1.2、observed/03 §4 |

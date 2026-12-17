# 原版行为对照（conformance）

这里放的是「原版 Xmind 做完某个操作之后，文档是什么样」的用例。`cargo xtask conform` 用我们自己的命令把每个用例重做一遍，逐条比对，生成 [docs/conformance.md](../docs/conformance.md)。

它解决的问题：功能对照清单里的「已接通」只说明命令存在，不说明行为和原版一样。以前要知道一不一样只能凭印象，现在写一个用例就能自动比。

```bash
cargo xtask conform              # 跑全部用例，重新生成 docs/conformance.md
cargo xtask conform boundary     # 只看 ID 里含 boundary 的用例，不写文件；开发某一项功能时用
cargo xtask conform --lock       # 把新变成「一致」的用例锁定
cargo xtask conform --check      # 总检查里用：报告过期、已锁定的用例退步，都失败
```

| 目录或文件 | 内容 |
|---|---|
| `cases/*.json` | 用例，一个文件一组 |
| `fixtures/*.json` | 起始文档：一串搭出这份文档的命令 |
| `locked.txt` | 已经一致、不许退步的用例 ID。只增不减 |

## 三种结果

| 结果 | 含义 | 该做什么 |
|---|---|---|
| 一致 | 步骤都能执行，预期全部成立 | 运行 `--lock` 锁定 |
| 不一致 | 命令都在，结果和原版记录不同，或命令拒绝执行 | 报告里写了差在哪。改代码，不要改预期 |
| 未接通 | 用到的命令还没有登记 | 这就是待办。做这个功能时，用例已经在等着了 |

**「一致」不等于验收通过。** 用例的依据是 [docs/observed/](../docs/observed/README.md)，那是别人测的。[验收表](../docs/acceptance.md)里的「原版实测通过」仍然要我们自己在原版上验证。

## 做一个功能时怎么用

1. 在 `docs/observed/01-命令行为.md` 找到原版的这条命令，看它的可信度和第五节的存疑。
2. 先写用例，后写代码。命令还没有时用例是「未接通」，这是正常的。
3. 实现命令，反复跑 `cargo xtask conform <筛选词>` 直到一致。
4. `cargo xtask conform --lock`，再 `cargo xtask gate`。

自己在原版上测到了新的行为，同样写成用例，`source` 写清原版版本、系统和测法，`trust` 写 `A`。

## 用例怎么写

```json
{
  "title": "这一组的名字，显示为报告里的小标题",
  "cases": [
    {
      "id": "boundary.add.leaf",
      "title": "选中一个没有子主题的分支，插入外框",
      "original": "editor.addBoundary",
      "source": "observed/01 §1.2",
      "trust": "A",
      "fixture": "default5",
      "steps": [{"run": "boundary.add", "args": {"topic": "@Main Topic 1"}}],
      "expect": [
        {"field": "boundaries", "of": "#root", "length": 1},
        {"field": "boundaries", "of": "#root", "at": "/0/rangeStart", "equals": 0}
      ],
      "note": "可选。报告里跟在「差在哪」后面"
    }
  ]
}
```

| 字段 | 说明 |
|---|---|
| `id` | 全部用例里唯一。建议以我们的命令 ID 开头，筛选时好找 |
| `original` | 原版的命令 ID，只用来回查实测记录 |
| `source` | 这条预期出自实测记录的哪一节 |
| `trust` | `A` 文档前后差分得出；`B` 冒烟测试（只知道主题数、标题、撤销）；`D` 界面探针；`量` 直接量到的数值 |
| `fixture` | `fixtures/` 下的文件名，不带扩展名 |
| `steps` | 依次执行的命令。`run` 是**我们的**命令 ID，`args` 是参数 |
| `expect` | 至少一条预期，按顺序检查，第一条不成立就判不一致 |

### 指代主题

参数和预期值里：

- `"@Main Topic 1"`：第一张画布里标题是 Main Topic 1 的第一个主题。
- `"#root"`：第一张画布的中心主题。
- `"#sheet"`：只用在 `field` 预期的 `of` 里，指第一张画布本身。

多选参数可以用数组传入，例如 `"topic": ["@甲", "@乙"]`。每一步执行前重新查找，所以后面的步骤可以引用前面步骤新建的主题。

### 步骤

```json
{"run": "boundary.add", "args": {"topic": "#root"}, "mayRefuse": true}
```

`mayRefuse`：原版在这里什么都不做时加上它。我们的命令拒绝执行也算对，后面配 `{"unchanged": true}`。不加的话，命令报错就判不一致。

### 预期

| 写法 | 检查什么 |
|---|---|
| `{"outline": ["根", "  子", "    孙 [callout]", "  * (折叠)"]}` | 第一张画布的整棵树。每深一层缩进两个空格；不是普通子主题的在标题后写 ` [类别]`；折叠的写 ` (折叠)`；整行写 `*` 表示标题不限 |
| `{"topics": 6}` | 第一张画布的主题总数，含标注、自由主题等 |
| `{"unchanged": true}` | 文档和执行步骤前完全一样 |
| `{"undo": 1}` | 撤销这么多步之后，文档回到执行步骤前。会真的撤销，所以放在最后 |
| `{"field": "markers", "of": "@标题", "at": "/0/markerId", "equals": "priority-1"}` | 主题在文件里的原始字段。`of` 省略时是中心主题；`at` 是 JSON 指针，省略时是整个字段 |
| `{"query": "topic.get", "args": {"topic": "@标题"}, "at": "/parent", "equals": "@另一个标题"}` | 执行任意一条查询命令，比较结果 |

`field` 和 `query` 的比较方式三选一：`"equals": 值`、`"length": 数组长度`、`"absent": true`（没有这一项）。

`field` 读的是模型里「还没有正式建模、原样保留」的字段。某个字段将来被正式建模后，改用 `query` 读。

## 只写记录里有的

- 预期只能来自 `docs/observed/` 里写明的事实。记录没说的不要补，拿不准的不核对，在 `note` 里说明。
- **C 档（冒烟无变化）不能写成「原版不改文档」的用例**，那批记录不可信。
- 第五节列为矛盾或存疑的点，不写进预期。
- 默认标题（「分支主题 N」等）是中文界面下的值，在 `note` 里注明。

## 现在还比不了的

- **版面尺寸。** `docs/observed/02-默认主题几何.md` 里有主题宽高和间距的实测值，但我们还没有返回布局结果的查询命令。有了之后用 `query` 就能写，不需要改运行器。另外字宽取决于字体，要先定好用什么量字。
- **选区。** 原版很多行为和「做完之后选中谁」有关，我们的选区只存在于窗口里，没有登记成命令。
- **多张画布。** `@标题` 和 `outline` 只看第一张画布。
- **打开现成的文件做起点。** 起始文档目前只能用命令搭。需要从样本文件开始时，再给起始文档加一种写法。

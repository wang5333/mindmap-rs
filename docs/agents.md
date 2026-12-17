# 用 AI Agent 控制

软件的每个功能都是一条登记在册的命令，界面、命令行和 Agent 调用的是同一条。Agent 通过 MCP（Model Context Protocol）接入，不绑定某一家：Claude Code、Claude 桌面版、Codex、Cursor、Gemini CLI 等支持 MCP 的工具都能用。

## 两种方式

| 方式 | 命令 | 适合 |
|---|---|---|
| 不开窗口，直接读写文件 | `mm mcp` 或 `mm mcp <文件>` | 批量生成、改文件、自动化 |
| 控制正在打开的窗口 | `mm mcp --attach` | 边看边让 Agent 改。改动立刻显示，可以在窗口里撤销 |

两种方式给 Agent 的工具完全一样：

- `mindmap_commands`：列出命令（ID、名称、参数），可以用 `filter` 缩小范围。
- `mindmap_run`：按顺序执行一组命令。一条失败就停下，返回每条的结果。

典型流程：`file.open` → `doc.outline`（取主题 ID）→ 若干修改 → `file.save`。

## 接入

先构建：`cargo build --release -p mm-cli`，得到 `target/release/mm`。下面的路径换成它的绝对路径。

Claude Code：

```bash
claude mcp add mindmap -- /绝对路径/mm mcp --attach
```

其他工具大多用同一种 JSON 配置（文件位置看各自的文档）：

```json
{
  "mcpServers": {
    "mindmap": { "command": "/绝对路径/mm", "args": ["mcp", "--attach"] }
  }
}
```

不想连窗口就去掉 `--attach`。

不支持 MCP 的 Agent 可以直接用命令行：`mm commands --json` 查命令，`mm run <文件> -c '<命令> <JSON 参数>' --save` 执行。

## 查找与替换

用 `doc.search` 预览，给 `edit.findReplace` 传入相同条件和替换文字。下面的例子把所有画布中标题和笔记里的“周一”换成“周二”，结果另存为副本。

```bash
mm run 计划.xmind -c 'doc.search {"text":"周一","includeNotes":true,"occurrence":0}'
mm run 计划.xmind -c 'edit.findReplace {"text":"周一","includeNotes":true,"replacement":"周二","all":true}' --out 计划副本.xmind
```

- 默认查找标题，不区分大小写。用 `caseSensitive: true` 区分大小写，`exact: true` 要求整个标题或整条笔记匹配。按字面匹配，替换文字可以为空。
- `occurrence` 从 0 起，按画布和大纲顺序逐处计数，每个主题先查标题再查笔记。查询时传入它可得到总数 `count` 和单处预览 `match`。不传则仍按主题返回列表。
- 替换时不传序号只替换第一处。单次替换后可从 `nextOccurrence` 继续查找。用 `all: true` 一次替换所有不重叠的匹配，不能同时传序号。返回的 `replaced` 是实际改动处数。一次命令可以一步撤销。
- 勾选“包含笔记”或传 `includeNotes: true` 时只搜笔记的纯文本。按位置查找和替换时，`skippedNotes` 表示缺少纯文本而跳过的笔记数。需要改写带格式的标题或笔记时，或改写后的字段总量超过 64 MiB 时，整次替换会被拒绝。
- 以上匹配规则是本项目约定，未经原版实机核对。

## 连到窗口是怎么回事

窗口启动时在本机回环地址（127.0.0.1）开一个端口，把端口号和随机口令写进只有当前用户能读的文件：

- macOS：`~/Library/Application Support/mindmap-rs/agent.json`
- Windows：`%APPDATA%\mindmap-rs\agent.json`

`mm mcp --attach` 读这个文件连过去。别的机器连不上；本机上能读到这个文件的程序（也就是以你的身份运行的程序）才能控制窗口。窗口关闭时文件会删掉。同时开多个窗口时，连到的是最后启动的那个。

## 现状

- 自动测试覆盖：协议握手、列命令、执行、出错、口令不对被拒、Agent 改动出现在窗口里并能撤销。
- 还没有做：设置里的开关（现在窗口一启动就开通道）、Agent 改动的确认/撤回界面、让 Agent 看到画面截图。
- 只在 macOS 上跑过；Windows 没有运行过。
- 窗口里的格式面板和菜单（macOS 顶部菜单栏、Windows 窗口内菜单栏）调用的也是这些命令，例如面板改文字颜色就是 `text.color`、改画布结构就是对中心主题执行 `structure.set`。所以 Agent 改样式和用户点面板效果相同，都能在窗口里撤销。面板「收起」和缩放一样是纯窗口动作，不是命令。

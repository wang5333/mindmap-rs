# 原版的命令行、MCP 与其他自动化入口

调研问题：本机 Xmind 27.01.05089 有没有自带的命令行或 MCP 接口，能**不操作界面**批量生成 `.xmind`，并且文件里带原版渲染的 `Thumbnails/thumbnail.png`？目的是批量造「每份只含一种功能」的最小样本当渲染标准答案。

- 调研时间：2026-12-15。
- 研究对象：`/Applications/Xmind.app`（27.01.05089，buildNumber 202611160640）的 `app.asar`（已解在 `tmp/xmind-unpacked/`），以及设置页指向的 npm 包 `@xmindltd/xmind-cli` 0.2.3（MIT 许可，只下载解包到 `tmp/xmind-gen/pkg/`，**没有运行**）。
- 每条后面标了依据：**读代码**＝读安装包或 npm 包文件得出；**实测**＝在本机实际执行过；**推断**＝没直接看到。

## 结论

**不能**。原版没有任何本地的、免登录的、能在后台生成 `.xmind` 的接口，更没有能输出原版渲染缩略图的接口。

| 入口 | 是否存在 | 能否用于批量生成带缩略图的样本 |
|---|---|---|
| 应用自身的命令行参数 | 有，但只能「打开文件」 | 不能。只会在界面里打开，不导出、不保存 |
| `xmind:` / `xmind-zen:` 网址 | 有 | 不能。只触发打开文件、打开设置、登录等界面动作 |
| Xmind MCP 服务器 | 有，但在云端 | 不能（不登录的前提下）。需浏览器 OAuth 登录，读写的是云端导图 |
| Xmind CLI（npm 包） | 有，但不在安装包里 | 不能（不登录的前提下）。文件命令要求登录；且没有渲染引擎，推断不产出原版渲染的缩略图 |
| AppleScript 字典 | 无 | — |
| 本地 HTTP / WebSocket 端口 | 无 | — |

## 1. 应用自身的命令行参数（读代码）

- 主进程启动时把 `process.argv` 记日志，然后逐个检查参数：
  - 以 `xmind-zen:` 开头的当作网址处理（见第 2 节）；
  - 以 `.xmind` 结尾且文件存在的，当作「打开文件」请求；
  - 以 `.md` / `.markdown` 结尾且文件存在的，转成 `import://markdown?source=<路径>`，在编辑器里打开为「未保存」的新导图；
  - 其他参数一律忽略。
- 没有任何导出、保存、无界面相关参数：包内搜不到 `--export`、`--headless`、`commander`、`yargs` 一类参数解析。
- 单实例：启动时申请单实例锁，拿不到就直接退出；后起的实例把参数交给已运行的实例（`second-instance` 事件），由它在界面里打开。macOS 的 `open-file`、`open-url` 事件走同一条路。
- 所以 `open -a Xmind foo.md` 之类最多是让正在运行的窗口多开一个未保存的导图，保存仍要在界面里做。按要求本次没有这样试（会动到老板正在用的实例）。

## 2. 网址协议（读代码 + 实测）

- `Info.plist` 登记了 `xmind`、`xmind-zen` 两个协议（**实测**：PlistBuddy 读出）；代码里启动时把 `xmind-zen` 设为默认处理程序。
- `xmind-zen://<host>/<path>?<参数>` 被转成内部路由 `POST /custom-url/xmind-zen/<host>/<path>`。包内登记的路由只有这些：`editor/open-file`、`editor/open-url`、`editor/import-file`、`preferences`、`feedback`、`about`、`login`、`login/google`、`check-subscribe`。另有任务栏用的 `taskbar:` 协议（`open-home`、`new-blank-map`）。
- 全部是打开窗口或对话框的界面动作，没有「生成并保存到某路径」的路由。

## 3. Xmind MCP 服务器（读代码）

- 设置窗口有「MCP 与 CLI」页，显示一个网址让用户填进 AI 工具的 MCP 设置。这个网址在代码里是固定拼出来的：国际区 `https://app.xmind.com/api/mcp`，中国区 `https://app.xmind.cn/api/mcp`。
- 也就是说 **MCP 服务器在云端**，不是本机进程。应用本身不监听任何端口（**实测**：`lsof` 看 Xmind 各进程，没有 LISTEN 的 TCP 端口）。
- 已有调研（`docs/inventory/07-设置.md` 第 5 节）记的官网说法：走浏览器 OAuth 登录，读写的是云端导图，约 22 个工具。本次没有联网核对工具列表，也没有连接（需要登录）。
- 推断：即使登录后能用，产物是云端导图，要拿到本地 `.xmind` 和缩略图还得另外下载，缩略图是否由云端渲染、尺寸多少都未知。

## 4. Xmind Skill 与 CLI（读 npm 包文件，未运行）

- 设置页给出的安装步骤（读代码）：`npm install -g @xmindltd/xmind-cli`，然后 `xmind auth login cn|global`，再 `xmind setup skills`；另有一句提示词，让 AI 代理从 `github.com/xmindltd/xmind-cli` 安装。CLI **不在安装包里**。
- npm 包信息（**实测**：`npm view`、`npm pack` 下载解包，没有安装、没有执行）：版本 0.2.3，MIT，要求 Node ≥ 20，命令名 `xmind`，运行时依赖只有 `open`、`undici`（后者是网络请求库）。主程序 `dist/cli.mjs` 约 5 MB，经过混淆。
- 包里自带的说明文件（`skills/xmind-file/SKILL.md` 等）写明：
  - **「File commands require login.」** 文件命令要求先 `xmind auth login`（区域参数必填），或 `xmind auth token <值> <cn|global>`。
  - 命令有 `generate`（按语义描述 JSON 编译成 `.xmind`，含计费/降级）、`advise`、`create --from-markdown <md> --skeleton <骨架> --color <配色> -o <文件>`、`batch`、`image`、`validate`、`skill list/show`。
  - 有积分计费：输出 JSON 里的 `billing.consumed` 记消耗的 Xmind 积分；没有积分或高级权限时降级到免费的 quick-map 配方。
  - 能写外框（boundary）、概要（summary）、布局、标注、编号、图片；说明里提到关系线是「legacy」操作，新输出默认不画关系线。
- 缩略图：混淆代码里能拆出 `Thumbnails/thumbnail.png` 这个条目路径常量（来自它打包的文件格式库），但包里**没有任何渲染引擎**（无 canvas 绘图库、无 resvg、无无头浏览器），依赖里也没有。推断：它写出的文件没有原版渲染的缩略图（最多是占位或沿用已有文件里的图）。没能运行验证。
- 结论：要用它就必须登录 Xmind 账号，部分功能还要积分，违反本次「不登录、不订阅」的约束；而且即使登录也很可能拿不到原版渲染的缩略图，满足不了「渲染标准答案」的目的。

## 5. 其他可能的入口（读代码 + 实测）

- **AppleScript**：`Info.plist` 里没有 `NSAppleScriptEnabled`、没有 `OSAScriptingDefinition`，Resources 里没有 `.sdef`（**实测**）。没有脚本字典。
- **本地服务**：主进程里唯一的 `createServer` 是一个临时静态文件服务（从 `localhost` 某个空闲端口起，用于内部加载下载的资源），不是对外接口。运行中没有监听端口（**实测**）。
- **配置目录**：`~/Library/Application Support/Xmind/` 下只有 `Electron v3`（Chromium 的缓存、Cookies、Local Storage 等），没有 MCP 或 CLI 的配置文件（**实测**，只列了目录名，没读内容）。
- **Electron 调试开关**：读了 Electron 框架二进制里的 fuse 字节（**实测**），`RunAsNode`、`EnableNodeOptionsEnvironmentVariable`、`EnableNodeCliInspectArguments` 都是开启的。理论上可以带 `--remote-debugging-port` 之类启动一个新实例，再用 Chrome 调试协议驱动编辑器保存文件，从而得到原版缩略图。但：
  - 单实例锁会让新实例在老板的 Xmind 运行时直接退出，必须先退出正在运行的 Xmind（本次禁止）；
  - 这是用调试协议操纵应用内部，等同于界面自动化，不是官方接口；是否违反用户协议没有查。
  - 本次**没有尝试**。要不要走这条路，由老板决定。

## 6. 缩略图尺寸（读文件，供参考）

- 包内自带模板的缩略图实测尺寸（`sips`）：2100×1299、2100×1299、1523×943、2097×1300、2044×1264。看起来宽度上限约 2100 像素、按导图比例缩放（推断），具体规则没查到。

## 7. 本次实际执行过的命令

- `pgrep -lf Xmind`（确认 Xmind 正在运行，之后没有启动、退出或连接它）。
- `PlistBuddy` 读 `Info.plist`；`lsof` 看监听端口；列配置目录名；Python 读 Electron fuse 字节；`sips` 量模板缩略图。
- `npm view @xmindltd/xmind-cli`；`npm pack` 下载到 `tmp/xmind-gen/pkg/` 并解包，只读文件。
- 想在 `tmp/` 里装依赖并运行 `xmind --help`，被权限系统拦下（理由：要下载并执行一个外部 npm 包，需老板确认），未执行。
- 没有生成任何样本文件，`tmp/xmind-gen/` 里只有下载的 npm 包。

## 8. 可选的后续路线（需老板决定）

1. **登录后用官方 CLI**：老板确认允许运行 `@xmindltd/xmind-cli` 并登录一个 Xmind 账号。可以先 `xmind create --from-markdown ... -o x.xmind` 造一份，用 `unzip -l` 看有没有缩略图、是不是真渲染。按上面的分析，大概率缩略图不可用，只能拿到「原版语义的 content.json」。
2. **调试协议驱动原版保存**：需要先退出正在运行的 Xmind，以调试端口重新启动，再脚本化调用编辑器的保存。能拿到真缩略图，但属于操纵内部，有协议风险，也会影响老板正在用的窗口。
3. **人工在界面里做**：由老板或界面自动化在原版里逐个建最小样本并保存（费额度，但最可靠），放进 `corpus/real/` 前按规定请老板确认。

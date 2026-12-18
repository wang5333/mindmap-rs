# mindmap-rs 交接与复验记录

2026-12-18，代码基线为 `codex/mindmap-543` 的 `960c5a5b`。请从包含本交接记录的最新主线开始。旧 A/B/C 分支均已合入，单独续用任一旧分支会缺少其他组的修改。原 DeepSeek 会话的任务编号不跨工具通用，交接以功能 ID 为准。

先读仓库根和项目的 AGENTS.md、项目 README、[功能清单](../parity-checklist.md)、[行为对照说明](../../conformance/README.md)。本轮只复验，未修产品代码。优先处理下面两项数据安全问题，再继续 543 项。先写失败测试，不改既有预期。分支并行时各用独立工作树，从同一最新基线开始，由负责人串行合并并重新生成清单。

## 先处理两项可复现的数据风险

### A 组　跨标签保存冲突仍会丢失剪切内容

位置见 [save_dirty_tabs](../../crates/session/src/lib.rs#L609)。普通跨页剪切已能保存两页，但当前按顺序写入，后一页冲突时前一页已落盘。以下步骤已在隔离样本复现，严禁用用户文件测试。

1. 用两份不同的临时文件 A、B。A 有一个普通子主题，B 只有根主题。运行一次带 `--save` 的 `mm run A.xmind`。
2. 依次执行 `edit.cut` 剪切该子主题、`file.newTab`、`file.open` 打开 B、`edit.paste` 粘贴到 B 根主题。
3. 再新建标签，重新打开磁盘上的 B，添加另一个子主题并执行 `file.save`。这相当于另一个编辑者先写入了 B。
4. 结束时自动保存报告 conflict，但 A 已删除原子主题，B 只含另一个子主题。剪切内容在两份磁盘文件里都不存在。

验收要求为冲突发生时不能丢失唯一副本，也不能覆盖外部更改。覆盖目标路径重复、第二页保存失败和不同标签顺序。只做预检查仍需考虑实际写入中途失败。

### C 组　PDF 导出拒绝覆盖的检查与落盘分离

位置见 [PDF 保存](../../crates/session/src/commands/pdf.rs#L54) 和 [共用写入函数](../../crates/session/src/store.rs)。对真实样本 xmindparser-2026-clockwise-summary.xmind 导出 PDF 时，目标最初不存在，未指定 overwrite。渲染开始后在临时目录独占新建同名标记文件。实测导出返回成功，标记文件变为 PDF。相同测试下 PNG 已拒绝覆盖。

未授权覆盖时应在最终落盘时原子拒绝已存在目标，借鉴 PNG/JPEG 路径。测试以受控同步点制造冲突，不依靠固定延时。另审查 [Office 导出](../../crates/session/src/commands/office.rs) 的相同写入模式，Office 尚未独立复现。

## 功能完整性

- B/C 组协作补联系线及标题渲染。对仅相差一条带标题联系的两个样本，PNG 文件逐字节相同。现在返回的 skippedRelationships、skippedRelationshipTitles 均正确报告 1，补上了提示，仍缺实际绘制。
- B 组概要画布拖动手柄已接入，无窗口测试通过。A 组重映射已保留恰好等于旧 ID 的笔记、标签和未知字段。
- A 组需核对从主题新建画布后的回链、原分支去留、富文本分段和层级方向。C 组需核对 PDF 范围入口。代码虽读取视图 scope 和 scale，当前 export.pdf 命令没有这两个参数，export.pdf.scope 仍未做。不要把推断计作原版实测。

## 清单与证据

[队列快照](queue.tsv) 共 543 个唯一 ID，已按本次生成清单更正 17 条已完成项的旧状态，保留原分组。快照中的“完成”只表示已接通且有自动测试。后续看实时清单，勿用快照覆盖它。

- 256 项有测试。剩余 287 项含未做 173、部分 7、待窗口 40、待系统 11、待服务 56。前两类合计 180 项，A 75、B 52、C 53。其余 107 项原队列的阻塞原因均为空，需逐条确认依赖，不能直接略过。
- 从 093a8ffd 到 960c5a5b 共 35 个提交，新增 17 项接通。复跑 cargo xtask parity --check、cargo xtask conform --check、cargo xtask gate 通过。716 个测试通过，0 忽略。行为对照 34/34 一致。Mac 和 Windows 真机验收各 0/94。未验证全部 256 项的端到端行为。
- 每项按项目约定运行 cargo xtask parity、cargo xtask conform --lock、cargo xtask gate，中文提交。涉及字段先看真实样本，缺证据登记复测。未经许可不删移文件、不付费、不发布、不操作日常桌面。

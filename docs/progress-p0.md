# P0 问题修复与真实进展记录

本文件在保留 [docs/audit-543](audit-543/README.md) 原始审计快照（基线 `bfc594af` / 审计 `06f9d6b0`）的前提下，逐项记录 35 项 P0 问题的真实修复进度、验证证据、残余差距与提交号。

> 口径约定：只有验证了实际行为与最终产物并通过 `cargo xtask gate` 的条目才登记为已完成；未完成部分如实列出。

## 已完成项

### 1. #479 `ai.agent.review` — 智能体事务隔离与安全审阅撤回
- **改前问题**：`ai.agent.review` 的 `revert` 直接调用通用 `session.undo()`，没有任何 AI 编辑时也会误撤人工新增的画布或人工编辑；缺少事务标识、预览与版本冲突检测。
- **改后实现**：
  - 在 `crates/session/src/history.rs` 引入事务来源（`TxnOrigin::User` / `TxnOrigin::Ai`）、审阅状态（`ReviewStatus::Pending` / `Accepted`）、基准版本号（`base_state`）和唯一事务标识（`ai-txn-<serial>`）。
  - 所有 `ai.*` 编辑命令以及通过 `Session::run_as_agent`（MCP `Host` 与桌面窗口桥接 `run_for_agent`）执行的编辑命令统一记为 `TxnOrigin::Ai`，普通用户操作记为 `TxnOrigin::User`。
  - `ai.agent.review` 新增 `preview` 动作，支持按 `txnId` 与 `expectedState` 预览、确认（`accept`）、安全撤回（`revert`）与反馈（`feedback`）。
  - 仅有人工修改、目标 AI 事务之后存在后续人工修改、已确认未指定 `txnId`、切换新文档标签页或版本不匹配时，明确返回 `conflict` 错误，文档、历史与脏状态保持不变。
- **验证证据**：
  - 单元测试/集成测试：`crates/session/tests/it/ai_ops_ext.rs` 中 `ai_agent_review_protects_manual_edits_and_tracks_transactions`（覆盖 7 组场景）与原有测试全部通过。
  - CLI 实测：`mm run -c 'sheet.add {"title":"人工新增"}' -c 'ai.agent.review {"action":"revert"}' -c 'doc.stats'` 正确返回 `code: "conflict"` 且拒绝误撤人工画布。
  - 全量门禁：`cargo xtask gate` 通过。
- **残余未完成部分**：桌面端交互式差异预览弹窗与提案级批量确认流程待后续 AI 面板迭代补齐。

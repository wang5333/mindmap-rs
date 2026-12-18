# P1 开放 AI 全量闭环进度（w6-ai）

基线：6f341675；分支：codex/mindmap-p1-ai；状态：**全部 18 项完成**。

## 提交记录

| commit | 内容 |
|---|---|
| 83b87efd | 实现P1 #482-492 开放 AI 全量闭环：真实模型管线 |
| ea2275e8 | 修订8项失效旧测试：按审计要求改为断言真实行为 |
| fc194075 | 实现P1 #493 CLI/MCP stdio 端到端真实进程验证 |

## 逐项证据

| # | 功能 | 证据测试 | 关键产物 |
|---|---|---|---|
| #482 | ai.provider 开放配置 | p1_ai_provider_error_paths_explicit | 4 协议（openai-compat/ollama/anthropic/command），capabilities 真实报告，拒绝明文 apiKey |
| #483 | ai.agent 真实对话 | p1_ai_agent_chat_streams_depth_and_mood_into_real_request | SSE 流式真实解析（streamChunks/streamed 计数），心情/深度/大纲/附件全部进 mock 捕获的请求体 |
| #484 | 深度推理 | p1_ai_agent_depth_deep_in_command_adapter_request | depth=deep 进进程适配器 payload；openai 映射 reasoning_effort=high；anthropic thinking budget |
| #485 | 未配置明确报错 | p1_ai_agent_unconfigured_provider_explicit_error_no_template | 错误信息含 ai.provider 配置指引，绝无模板拼接 |
| #486 | 提案-确认执行 | p1_ai_agent_proposal_confirm_execute_pipeline | 提案白名单校验、逐条事务可撤销、危险命令拒绝、讨论模式执行层硬拒绝 |
| #487 | 会话持久化隔离 | p1_ai_agent_sessions_file_isolation_and_persistence | storeDir/ai-sessions 按文档 sha256 隔离、跨 Session 重载、50 会话上限 |
| #488 | 附件真实内容 | p1_ai_agent_attachments_real_content_and_limits | 真实文件字节进请求、image_url 多模态块、512KB 上限、截断标记、缺失文件报错 |
| #489 | 连接器真实 HTTP | p1_ai_agent_connectors_real_http_pipeline | webRead HTML 正文抽取、webSearch 真实 GET、notion Bearer 读写、未授权报错 |
| #490 | createWithAI 抓取 | p1_ai_create_with_ai_link_and_youtube_real_fetch | link 正文进请求、youtube captionTracks→字幕 XML、404/无字幕明确报错 |
| #491 | 生成命令真实校验 | p1_ai_work_breakdown_grow_ideas_todo_explain_generate | 模型输出结构化校验拒绝空数组/超长、撤销还原 |
| #492 | todo/explain 预览管线 | p1_ai_todo_context_preview_confirm_pipeline / p1_ai_explain_preview_then_confirm_write | 默认 preview 不写、confirm 写入+任务扩展、撤销 |
| #488b | mapRefine 语义提案 | p1_ai_map_refine_semantic_proposal_pipeline | id\|title 清单进模型、from 一致性校验防误改、confirm 写入可撤销 |
| #489b | reorganize semantic | p1_ai_reorganize_semantic_preserves_references | 严格排列校验（缺/多/未知 ID 拒不动笔）、Op::Move 保留关系线/链接/附件引用、撤销 |
| #490b | thinking 真实轨迹 | p1_ai_thinking_real_trace_copy_and_note | 无记录明确报错不编造、copy 含真实任务与模型名、addToNote 追加保留原笔记 |
| #491b | credits 不绑定计费 | p1_ai_credits_real_usage_or_unknown_no_self_increase | balance 如实 null、purchase/consume 拒绝、usageEndpoint 真实查询、失败如实报告 |
| #492b | cli 真实安装 | p1_ai_cli_install_detection_and_skill_package | 复制真实字节+执行验证+chmod、skillPackage 生成真实 SKILL.md+命令注册表、uninstall 前再验证 |
| #493 | CLI/MCP stdio | p1_mm_mcp_stdio_end_to_end_real_process（crates/cli） | 真实 mm 子进程 JSON-RPC 全链路、命令发现、写入读回、-32700 协议错误 |
| — | 注册表导出 | p1_mm_commands_json_export_is_real_registry | 100+ 条真实命令含 ai.* 开放命令 |

## 验证结果

- `cargo test -p mm-session --test it --locked`：534 passed / 0 failed
- `cargo test -p mm-cli --test it --locked`：5 passed / 0 failed
- `cargo test -p mm-agent --test it --locked`：8 passed / 0 failed
- `cargo clippy -p mm-session -p mm-cli -p mm-agent --all-targets --locked -- -D warnings`：0 error
- 全部使用私有 target（规避共享目录 rlib 竞态，遵循主代理通告）

## 受限项说明

- SSE 流式证据以 mock 回环服务的真实 HTTP 字节为准；真实外网服务未测（测试禁真实外网）。
- usageEndpoint 验证用回环 mock，未对真实服务商验证格式。

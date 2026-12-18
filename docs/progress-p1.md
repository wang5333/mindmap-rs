# P1 真实性开发进度记录

本文件持续记录针对 `docs/audit-543/remaining.tsv` 中 **136 项 P1** 功能的真实改造、验证证据与 Git 提交号。
`docs/audit-543/` 下的原始审计文件保持原样不动；35 项 P0 的完整记录见 `docs/progress-p0.md`（已 35/35 全部清零）。

---

## 已完成并验证（持续更新）

### 1. #6 `app.checkForUpdates`、#22 `file.openRecent`、#36 `file.properties`、#39 `import.otherMindMap`、#43 `import.textBundle`、#44 `import.word`、#46 `import.template`、#59 `export.textBundle`（8 项 P1）
- **改前问题**：
  - `import.word` 未解析 `w:ind` 缩进与 `w:ilvl`/带空格标题样式，自导出 3 主题 DOCX 回读多插根节点变成 4 主题；
  - `import.otherMindMap` 把 JSON（MindMeister/Lighten）与 XML（MindManager `.mmap`/iThoughts）拍扁为一维列表；
  - `export.textBundle` / `import.textBundle` 仅导出/导入 `text.md`，不带 `assets/` 资源往返；
  - `import.template` 仅重建标题树，丢失源模板包内资源、`xmind:#` 内部跳转与关系线；
  - `app.checkForUpdates` 写死 `latestVersion = current`；`file.openRecent` 重启即空且不处理失效路径；`file.properties` 缺少版本数、加密与资源统计。
- **改后实现**：
  - `import.word` 解析 `Heading`/`Title`/`w:ilvl`/`w:ind w:left` 精确深度，首段为根节点时不伪造额外父节点；
  - `import.otherMindMap` 新增显式栈 `json_tree_to_markdown` 与 `nested_xml_to_markdown`，完整保留多层父子层级；
  - `crates/export/src/textbundle.rs` 新增 `textpack_with_assets`，`export.textBundle` 与 `import.textBundle` 双向打包并还原 `assets/` 图片与附件至 `.xmind` 包内资源；
  - `import.template` 迁移全部 `resources/` 字节、重映射 `xmind:#<id>` 内部链接并还原画布 `relationships` 与端点 `pinned`；
  - `app.checkForUpdates` 支持远端/本地更新清单真实 SemVer 比较与失败报错；`file.openRecent` 持久化至 `recent.json` 并支持 `exists` 检测与 `pruneMissing: true` 清理；`file.properties` 汇报真实 `versionCount`、`resourceCount`、`encrypted`、`pendingSyncCount`。
- **验证证据**：
  - 集成测试：`crates/session/tests/it/import_ext.rs` 新增 `p1_word_other_mindmap_textbundle_template_updates_recent_and_properties` 逐项验证全部 8 项 P1。
  - 全量门禁：`cargo xtask gate` 通过。

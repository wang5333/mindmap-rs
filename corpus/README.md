# 样本库

所有文件兼容性结论都来自这里的样本。每个样本在 `manifest.json` 里登记来源和内容摘要，登记之后不再改动。

| 目录 | 内容 |
|---|---|
| `real/` | 原版 Xmind 保存的文件。目前 13 份，都取自公开仓库里的示例或测试夹具（4 份来自 Xmind 官方的 `xmindltd` 组织），其中 10 份能通过重写检查，3 份只读（两份 XML 一代、一份加密文件）。全部带原版渲染的缩略图 `Thumbnails/thumbnail.png`，可当作版面的标准答案 |
| `synthetic/` | 本项目自己生成或手工构造的文件，只能证明读写器自洽，不能证明和原版兼容 |

## 加一个原版样本

1. 在原版 Xmind 里做一个只包含一种功能的小文件（例如只加一条关系线），保存。
2. 复制到 `real/`，文件名写清内容和版本，例如 `relationship-mac-27.01.xmind`。不要放含私人内容的文件。
3. 运行 `cargo xtask corpus`，它会报出这个文件的 sha256。
4. 在 `manifest.json` 里加一项：

   ```json
   {
     "path": "real/relationship-mac-27.01.xmind",
     "sha256": "<上一步报出的值>",
     "origin": "xmind-app",
     "made_by": "Xmind 27.01.05089 / macOS 15",
     "expect": "roundtrip",
     "note": "讲稿 → 演示 的单向关系线，标签「依赖」"
   }
   ```

   不是自己做、而是从公开仓库取来的样本，再加一个 `source` 字段，写下载网址（最好是带提交哈希的永久链接）和该仓库的许可证，例如 `"https://github.com/xmindltd/xmind-embed-viewer/blob/<提交>/public/test-1.xmind（MIT）"`。`made_by` 照抄文件自己 `metadata.json`（XML 一代是 `meta.xml`）里的 creator 名称和版本，没有就写「未知」。只取明确作为示例或测试夹具的文件，不取含私人内容的。

5. 运行 `cargo test -p mm-format-xmind`。通过后把 `crates/format-xmind/tests/it/corpus.rs` 里的下限加一。

`expect` 的取值：

- `roundtrip`　必须可编辑，重写后内容完全一致。
- `readonly`　必须只读打开，并且能原样另存。
- `known-gap`　目前处理不了，先登记在案。测试会报告它的现状，但不因此失败。

运行 `cargo run -p mm-cli -- inspect <文件>` 可以看到一个样本里有哪些字段是软件还不认识的。

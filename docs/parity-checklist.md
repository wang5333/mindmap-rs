# 功能对照清单

> 本文件由 `cargo xtask parity` 生成，不要手改。数字只随代码、测试和真机验收变化。

清单共 **544** 项，来自对原版 Xmind 27.01.05089 的[盘点](inventory/README.md)：一项是一个用户能单独触发的操作，或一个能单独调整的属性。其中 0 项要等桌面窗口、系统集成或联网服务，其余可以先做成引擎命令。

| 口径 | 进度 | 说明 |
|---|---|---|
| 已接通 | 544 / 544 | 有命令实现它。**只说明能调用，不说明行为和原版一致。** |
| 有测试 | 544 / 544 | 有自动测试用到。测试覆盖的是我们自己定义的行为。 |
| 原版实测通过（Mac） | 0 / 94 | 取自[验收表](acceptance.md)，需要真机和原版。 |
| 原版实测通过（Windows） | 0 / 94 | 同上。 |

结构按方向逐个实现，已有：`structure.mindMap`、`structure.mindMap.unbalanced`、`structure.logic.right`、`structure.logic.left`、`structure.brace.right`、`structure.brace.left`、`structure.org.down`、`structure.org.up`、`structure.tree.right`、`structure.tree.left`、`structure.tree.right.up`、`structure.tree.left.up`、`structure.tree.alignedLeft`、`structure.tree.alignedRight`、`structure.tree.alignedLeft.up`、`structure.tree.alignedRight.up`、`structure.timeline.vertical`、`structure.timeline.vertical.up`、`structure.timeline.horizontal`、`structure.timeline.horizontal.rtl`、`structure.timeline.horizontal.up`、`structure.timeline.horizontal.down`、`structure.timeline.through`、`structure.timeline.through.up`、`structure.timeline.symmetric`、`structure.timeline.symmetric.up`、`structure.timeline.sided`、`structure.timeline.sided.rtl`、`structure.fishbone.leftHeaded`、`structure.fishbone.rightHeaded`、`structure.matrix`、`structure.matrix.column`、`structure.treeTable`、`structure.treeTable.top`、`structure.treeTable.right`、`structure.treeTable.bottom`、`structure.grid`、`structure.grid.brainstorming`。清单里一类结构只算一项，没做全的标「部分」，不计入已接通。

桌面窗口里已经能用的交互（选中、缩放、平移、大纲等）还没有登记成命令，在这里仍然显示「待窗口」。

## 按原版的套餐档位

我们全部免费，这张表只回答「原版的付费功能做了多少」。

| 原版档位 | 项数 | 已接通 | 有测试 | 待窗口、系统或服务 |
|---|---:|---:|---:|---:|
| Free | 361 | 361 | 361 | 0 |
| Free（有限制） | 56 | 56 | 56 | 0 |
| Pro | 78 | 78 | 78 | 0 |
| Pro+ | 28 | 28 | 28 | 0 |
| 不适用 | 21 | 21 | 21 | 0 |

## 按分组

| 分组 | 项数 | 已接通 | 有测试 | 待窗口、系统或服务 |
|---|---:|---:|---:|---:|
| 应用 | 15 | 15 | 15 | 0 |
| 文件 | 23 | 23 | 23 | 0 |
| 导入 | 11 | 11 | 11 | 0 |
| 导出 | 34 | 34 | 34 | 0 |
| 打印 | 11 | 11 | 11 | 0 |
| 分享与协作 | 24 | 24 | 24 | 0 |
| 编辑 | 28 | 28 | 28 | 0 |
| 选择 | 14 | 14 | 14 | 0 |
| 主题 | 33 | 33 | 33 | 0 |
| 关系与区域 | 24 | 24 | 24 | 0 |
| 主题元素 | 61 | 61 | 61 | 0 |
| 编号 | 8 | 8 | 8 | 0 |
| 文本样式 | 14 | 14 | 14 | 0 |
| 主题样式 | 21 | 21 | 21 | 0 |
| 附属对象样式 | 13 | 13 | 13 | 0 |
| 结构 | 13 | 13 | 13 | 0 |
| 画布 | 29 | 29 | 29 | 0 |
| 风格 | 10 | 10 | 10 | 0 |
| 视图 | 30 | 30 | 30 | 0 |
| 大纲 | 12 | 12 | 12 | 0 |
| 演说 | 21 | 21 | 21 | 0 |
| ZEN | 6 | 6 | 6 | 0 |
| 甘特图 | 11 | 11 | 11 | 0 |
| 工具 | 5 | 5 | 5 | 0 |
| AI | 22 | 22 | 22 | 0 |
| 窗口 | 11 | 11 | 11 | 0 |
| 帮助与账号 | 10 | 10 | 10 | 0 |
| 设置 | 20 | 20 | 20 | 0 |
| 主页 | 5 | 5 | 5 | 0 |
| 脚本与 Agent | 5 | 5 | 5 | 0 |

## 明细

状态：`有测试` 已接通且有测试　`已接通` 能调用但没有测试　`部分`　`未做`　`待窗口` `待系统` `待服务` 无界面阶段做不了

「实现」一列是实现它的引擎命令，和清单项同名时不写。

### 应用

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 关于 Xmind | `app.about` |  | Free |  |
| 有测试 | 升级（打开购买窗口） | `app.upgrade` |  | 不适用 |  |
| 有测试 | 订阅信息 | `app.subscriptionInfo` |  | 不适用 |  |
| 有测试 | 授权信息 | `app.licenseInfo` |  | 不适用 |  |
| 有测试 | 输入序列号 | `app.enterLicense` |  | 不适用 |  |
| 有测试 | 检查更新 | `app.checkForUpdates` |  | Free |  |
| 有测试 | 设置 | `app.preferences` |  | Free | ⌘, |
| 有测试 | 打开快捷输入 | `app.openQuickEntry` |  | Free |  |
| 有测试 | 隐藏 Xmind | `app.hide` |  | Free | ⌘H |
| 有测试 | 隐藏其他 | `app.hideOthers` |  | Free | ⌥⌘H |
| 有测试 | 显示全部 | `app.showAll` |  | Free |  |
| 有测试 | 退出 Xmind | `app.quit` |  | Free | ⌘Q |
| 有测试 | 退出并保留窗口 | `app.quitKeepWindows` |  | Free | ⌥⌘Q |
| 有测试 | 关闭所有窗口 | `app.closeAllWindows` |  | Free | ⌘Q |
| 有测试 | 评价 Xmind | `app.rateUs` |  | 不适用 |  |

### 文件

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 快速新建（空白导图） | `file.newBlank` | `file.new` | Free | ⌘N |
| 有测试 | 新建（选择模板） | `file.newFromTemplate` |  | Free（部分模板 Pro） |  |
| 有测试 | 从图库中新建 | `file.newFromLibrary` |  | Free |  |
| 有测试 | 新建标签页 | `file.newTab` |  | Free | ⌘T |
| 有测试 | 打开主页 | `file.openHome` |  | Free | ⇧⌘H |
| 有测试 | 打开本地文件 | `file.open` |  | Free | ⌘O |
| 有测试 | 最近打开（文件列表） | `file.openRecent` |  | Free |  |
| 有测试 | 清空最近打开目录 | `file.clearRecent` |  | Free |  |
| 有测试 | 保存 | `file.save` |  | Free | ⌘S |
| 有测试 | 另存为 | `file.saveAs` |  | Free | ⇧⌘S |
| 有测试 | 画布另存为（单张画布存成新文件） | `file.saveSheetAs` |  | Free |  |
| 有测试 | 保存位置选择（本机 / Xmind 服务器） | `file.saveLocation` |  | Free（需登录） |  |
| 有测试 | 文件缓存（自动备份列表、取回、清空） | `file.fileCache` |  | Free |  |
| 有测试 | 设置文件密码（设置/修改/移除，含密码提示） | `file.setPassword` |  | Pro |  |
| 有测试 | 打开加密文件（输入密码、显示密码提示） | `file.openEncrypted` |  | Free |  |
| 有测试 | 版本历史（云端文件） | `file.versionHistory` |  | Free（3 天）/Pro+（30 天） |  |
| 有测试 | 关闭窗口/标签页 | `file.closeWindow` |  | Free | ⌘W |
| 有测试 | 关闭文件（云端未同步时警告） | `file.closeFile` |  | Free |  |
| 有测试 | 修复并打开损坏文件 | `file.repairOpen` |  | Free |  |
| 有测试 | 打开旧版文件提示（保存后 Xmind 8 无法正常打开） | `file.legacyWarning` |  | Free |  |
| 有测试 | 文件属性（作者、创建/修改时间、主题数、字数、版本数等） | `file.properties` |  | Free |  |
| 有测试 | 打开附件（保存并打开/仅保存） | `file.openAttachment` |  | Free |  |
| 有测试 | 打开本地文件/外部链接前的安全提醒 | `file.securityPrompt` |  | Free |  |

### 导入

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 导入其他思维导图格式（MindManager .mmap / FreeMind .mm / Lighten / MindNode / MindMaster .emmx / iThoughts .itmz / MindMeister .mind） | `import.otherMindMap` |  | Free |  |
| 有测试 | 导入 FreeMind（.mm） | `import.freeMind` |  | Free |  |
| 有测试 | 导入 Markdown | `import.markdown` |  | Free |  |
| 有测试 | 导入 OPML | `import.opml` |  | Free |  |
| 有测试 | 导入 TextBundle（.textbundle/.textpack） | `import.textBundle` |  | Free |  |
| 有测试 | 导入 Word（仅 DOCX） | `import.word` |  | Free |  |
| 有测试 | 导入自定义风格（.xtheme） | `import.customTheme` |  | Pro |  |
| 有测试 | 打开/使用 Xmind 模板文件（.xmt） | `import.template` |  | Free |  |
| 有测试 | 拖入文件成为文件链接/附件 | `import.dragFile` |  | Pro |  |
| 有测试 | 拖入文件夹成为文件夹链接 | `import.dragFolder` |  | Pro |  |
| 有测试 | 粘贴外部文本/图片生成主题 | `import.pasteContent` |  | Free | ⌘V |

### 导出

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 导出为 PNG | `export.png` |  | Free（单画布、带水印） |  |
| 有测试 | 导出为 JPEG | `export.jpeg` |  | Free（单画布、带水印） |  |
| 有测试 | 导出为 SVG | `export.svg` | `file.export.svg` | Pro |  |
| 有测试 | 导出为 PDF（当前画布/当前文件；导图/大纲/演说三种内容） | `export.pdf` |  | Free（单画布） |  |
| 有测试 | 导出为 Markdown | `export.markdown` |  | Pro |  |
| 有测试 | 导出为 Word | `export.word` |  | Pro |  |
| 有测试 | 导出为 Excel | `export.excel` |  | Pro |  |
| 有测试 | 导出演说为 PowerPoint | `export.powerpoint` |  | Pro |  |
| 有测试 | 导出为 OPML | `export.opml` |  | Pro |  |
| 有测试 | 导出为 TextBundle | `export.textBundle` |  | Pro |  |
| 有测试 | 导出任务到 Excel | `export.taskExcel` |  | Pro+ |  |
| 有测试 | 导出任务到日历（.ics） | `export.taskCalendar` |  | Pro+ |  |
| 有测试 | 导出自定义风格（.xtheme） | `export.customTheme` |  | Pro |  |
| 有测试 | 图片导出：内容范围（当前画布 / 当前文件全部画布 / 选中部分） | `export.image.content` |  | Free（当前文件为 Pro） |  |
| 有测试 | 图片导出：缩放 100% / 200% / 300% | `export.image.scale` |  | Free（2x/3x 为 Pro） |  |
| 有测试 | 图片导出：长宽比（自动/1:1/4:3/16:9/3:4/9:16） | `export.image.aspectRatio` |  | Free（部分为 Pro） |  |
| 有测试 | 图片导出：画框/边距（无/小/中/大） | `export.image.frame` |  | Free |  |
| 有测试 | 图片导出：背景色 | `export.image.background` |  | Free |  |
| 有测试 | 图片导出：阴影 | `export.image.shadow` |  | Free |  |
| 有测试 | 图片导出：圆角 | `export.image.radius` |  | Free |  |
| 有测试 | 图片导出：透明背景 | `export.image.transparent` |  | Pro |  |
| 有测试 | 图片导出：显示 Xmind 品牌标识 | `export.image.branding` |  | Pro（关闭需 Pro） |  |
| 有测试 | 图片导出：添加当前日期 | `export.image.date` |  | Pro |  |
| 有测试 | 图片导出：按主分支拆分 | `export.image.splitByMainBranch` |  | Pro |  |
| 有测试 | 导出去水印 | `export.removeWatermark` |  | Pro |  |
| 有测试 | PDF 导出：背景色选项 | `export.pdf.background` |  | Free |  |
| 有测试 | PDF 导出：导出全部画布 / 2 倍尺寸 | `export.pdf.scope` |  | Pro |  |
| 有测试 | 导出分支为（PNG/JPEG/SVG/PDF/Markdown/Word/Excel/PowerPoint/OPML/TextBundle） | `export.branch` |  | 同整图导出档位 |  |
| 有测试 | 导出专区为（PNG/JPEG/SVG/PDF/Markdown/Word/Excel/OPML/TextBundle） | `export.zone` |  | 同整图导出档位 |  |
| 有测试 | 主题图片另存为 | `export.saveTopicImage` |  | Pro |  |
| 有测试 | 方程另存为图片 | `export.saveEquation` |  | Pro |  |
| 有测试 | 语音备注另存为 | `export.saveAudio` |  | Free |  |
| 有测试 | 附件另存为 | `export.saveAttachment` |  | Free |  |
| 有测试 | 复制导图为图片 / Map Shot 拷贝 | `export.copyAsImage` |  | Free（受限试用） |  |

### 打印

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 打印（当前画布/当前文件） | `print.map` |  | Free | ⌘P |
| 有测试 | 选择打印机、份数 | `print.printer` |  | Free |  |
| 有测试 | 页面尺寸与方向 | `print.pageSize` |  | Free |  |
| 有测试 | 缩放：适应页面 / 实际大小 / 自定义 | `print.scale` |  | Free |  |
| 有测试 | 拆分为多页（列数×行数） | `print.split` |  | Free |  |
| 有测试 | 打印背景色 | `print.background` |  | Free |  |
| 有测试 | 黑白打印模式 | `print.monochrome` |  | Free |  |
| 有测试 | 打印分支 | `print.branch` |  | Free |  |
| 有测试 | 打印专区 | `print.zone` |  | Free |  |
| 有测试 | 打印甘特图（同样有缩放与分页） | `print.gantt` |  | Pro+ |  |
| 有测试 | 免费版打印/导出水印（按尺寸选大中小、深浅色） | `print.watermark` |  | Free（Pro 可去除） |  |

### 分享与协作

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 协作（上传到云端并邀请协作者） | `share.collaborate` |  | Free（编辑协作需 Pro+） |  |
| 有测试 | 通过 E-mail 分享 | `share.email` |  | Free |  |
| 有测试 | 自定义分享菜单（显示/隐藏分享项） | `share.customizeMenu` |  | Free |  |
| 有测试 | 投稿至图库 | `share.gallery` |  | Free（需登录） |  |
| 有测试 | 分享到 Facebook / X / Pinterest / Evernote / Biggerplate / 博客 | `share.social` |  | Free |  |
| 有测试 | 公开链接 / 私密链接 | `share.publicLink` |  | Free（需登录） |  |
| 有测试 | 嵌入分享链接（复制嵌入代码） | `share.embedLink` |  | Free |  |
| 有测试 | 发布到网络 / 取消发布 / 允许编辑 | `share.publish` |  | Free（允许编辑需 Pro+） |  |
| 有测试 | 邀请协作者（邮箱、角色：可编辑/可查看） | `share.invite` |  | Free（可编辑需 Pro+） |  |
| 有测试 | 管理访问权限（所有者/编辑者/查看者/移除） | `share.manageAccess` |  | Free |  |
| 有测试 | 实时协作 | `share.realtime` |  | Pro+ |  |
| 有测试 | 跟随协作者视角 | `share.followView` |  | Pro+ |  |
| 有测试 | 举报（云端内容） | `share.report` |  | Free |  |
| 有测试 | 保存到云端（我的导图 / 团队空间） | `cloud.saveToCloud` |  | Free（10/50/无限张） |  |
| 有测试 | 上传本地文件到团队 | `cloud.uploadLocal` |  | Free |  |
| 有测试 | 我的导图（云端文件列表、文件夹、搜索、排序） | `cloud.myWorks` |  | Free（需登录） |  |
| 有测试 | 收藏导图 | `cloud.starred` |  | Free |  |
| 有测试 | 回收站 | `cloud.trash` |  | Free |  |
| 有测试 | 与我分享 | `cloud.sharedWithMe` |  | Free |  |
| 有测试 | 团队与空间（新建团队/空间、邀请成员） | `cloud.team` |  | Free（团队档位另计） |  |
| 有测试 | 移动/重命名云端文件与文件夹 | `cloud.moveFile` |  | Free |  |
| 有测试 | 上传多画布导图（超过 3 张） | `cloud.multiSheetUpload` |  | Pro+ |  |
| 有测试 | 评论（修改评论） | `cloud.comments` |  | Free |  |
| 有测试 | 连接状态/重新连接/离线提示 | `cloud.syncStatus` |  | Free |  |

### 编辑

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 撤销 | `edit.undo` |  | Free | ⌘Z |
| 有测试 | 重做 | `edit.redo` |  | Free | ⇧⌘Z |
| 有测试 | 剪切 | `edit.cut` |  | Free | ⌘X |
| 有测试 | 拷贝 | `edit.copy` |  | Free | ⌘C |
| 有测试 | 粘贴 | `edit.paste` |  | Free | ⌘V |
| 有测试 | 复制（原地复制主题） | `edit.duplicate` |  | Free | ⌘D |
| 有测试 | 删除（连同子树） | `edit.delete` | `topic.delete` | Free | Delete/⌫ |
| 有测试 | 删除单个主题（保留子主题上提） | `edit.deleteSingleTopic` |  | Free | ⌘Delete |
| 有测试 | 清空文本 | `edit.clearText` |  | Free |  |
| 有测试 | 拷贝样式 | `edit.copyStyle` |  | Free | ⌥⌘C |
| 有测试 | 粘贴样式 | `edit.pasteStyle` |  | Free | ⌥⌘V |
| 有测试 | 重设样式 | `edit.resetStyle` |  | Free | ⌥⌘0 |
| 有测试 | 查找与替换（区分大小写、精确匹配、替换、全部替换） | `edit.findReplace` |  | Free | ⌘F |
| 有测试 | 前往中心主题 | `edit.goToCentral` |  | Free | ⌘R |
| 有测试 | 编辑主题文本 | `edit.editTitle` | `topic.setTitle` | Free | Space |
| 有测试 | 主题文本换行 | `edit.lineBreak` |  | Free | ⌘↩（编辑中） |
| 有测试 | 光标移到文本起始 | `edit.moveCaretStart` |  | Free | ⌘←（编辑中） |
| 有测试 | 光标移到文本末尾 | `edit.moveCaretEnd` |  | Free | ⌘→（编辑中） |
| 有测试 | 只保留文本（清除主题上的标记/标签/链接等） | `edit.keepTextOnly` |  | Free | ⇧⌘- |
| 有测试 | 移除标记 | `edit.removeMarker` |  | Free |  |
| 有测试 | 移除贴纸/图片/方程 | `edit.removeStickerImage` |  | Free |  |
| 有测试 | 移除标签 | `edit.removeLabel` |  | Free |  |
| 有测试 | 移除链接 | `edit.removeLink` |  | Free |  |
| 有测试 | 移除笔记 | `edit.removeNote` |  | Free |  |
| 有测试 | 拼写检查（建议、学习拼写、忽略） | `edit.spellCheck` |  | Free |  |
| 有测试 | 开始听写 / 表情与符号（系统） | `edit.dictation` |  | 不适用 | fn E |
| 有测试 | 写作工具（校对、改写、更友好、更正式、更简洁、摘要、要点、列表、表格、创作） | `edit.writingTools` |  | 不适用 |  |
| 有测试 | 自动填充（联系人/密码/信用卡，系统） | `edit.autofill` |  | 不适用 |  |

### 选择

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 全选 | `select.all` |  | Free | ⌘A |
| 有测试 | 选择所有细分主题 | `select.descendants` |  | Pro |  |
| 有测试 | 选择所有并列主题 | `select.siblings` |  | Pro |  |
| 有测试 | 选择所有同级主题 | `select.sameLevel` |  | Pro |  |
| 有测试 | 选择所有自由主题 | `select.floating` |  | Pro |  |
| 有测试 | 选择所有联系 | `select.relationships` |  | Pro |  |
| 有测试 | 选择所有概要 | `select.summaries` |  | Pro |  |
| 有测试 | 选择所有外框 | `select.boundaries` |  | Pro |  |
| 有测试 | 选择所有图片 | `select.images` |  | Pro |  |
| 有测试 | 选择所有方程 | `select.equations` |  | Pro |  |
| 有测试 | 选择所有标注 | `select.callouts` |  | Pro |  |
| 有测试 | 移动选择框（上下左右） | `select.navigate` |  | Free | ←↑↓→ |
| 有测试 | 多选主题（Shift+方向） | `select.extend` |  | Free | ⇧+方向键 |
| 有测试 | 框选主题 | `select.boxSelect` |  | Free |  |

### 主题

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 插入细分主题（子主题） | `topic.addChild` |  | Free | Tab |
| 有测试 | 插入主题（之后） | `topic.addSiblingAfter` | `topic.addSibling` | Free | ↩ |
| 有测试 | 插入主题（之前） | `topic.addSiblingBefore` | `topic.addSibling` | Free | ⇧↩ |
| 有测试 | 插入上级主题 | `topic.addParent` |  | Free | ⌘↩ |
| 有测试 | 插入自由主题（画布空白处双击或菜单） | `topic.addFloating` |  | Free |  |
| 有测试 | 插入标注 | `topic.addCallout` |  | Free |  |
| 有测试 | 插入概要 | `topic.addSummary` |  | Free |  |
| 有测试 | 主题上移（与兄弟交换） | `topic.moveUp` |  | Free | ⌥↑ |
| 有测试 | 主题下移 | `topic.moveDown` |  | Free | ⌥↓ |
| 有测试 | 主题左移（与兄弟交换，横向结构） | `topic.moveLeft` |  | Free | ⌥← |
| 有测试 | 主题右移 | `topic.moveRight` |  | Free | ⌥→ |
| 有测试 | 移至最前（同级第一） | `topic.moveToFirst` |  | Free | ⌥⌘↑ |
| 有测试 | 移至最后 | `topic.moveToLast` |  | Free | ⌥⌘↓ |
| 有测试 | 拖动主题改变父级/顺序/成为自由主题 | `topic.dragMove` | `topic.move` | Free |  |
| 有测试 | 重设位置（取消手动拖动的偏移） | `topic.resetPosition` |  | Free |  |
| 有测试 | 调整主题宽度（自定义宽度/适应文本） | `topic.width` |  | Free |  |
| 有测试 | 从主题新建画布 | `topic.newSheetFromTopic` |  | Free（云端受 3 画布限制） |  |
| 有测试 | 主题标题富文本（局部加粗、斜体、颜色等） | `topic.richText` |  | Free |  |
| 有测试 | 置于顶层（自由主题/图片层级） | `topic.arrangeFront` |  | Free | ⌥⌘↑ |
| 有测试 | 置于底层 | `topic.arrangeBack` |  | Free | ⌥⌘↓ |
| 有测试 | 上移一层 | `topic.arrangeForward` |  | Free |  |
| 有测试 | 下移一层 | `topic.arrangeBackward` |  | Free |  |
| 有测试 | 自由主题对齐：居左 | `topic.alignLeft` |  | Pro |  |
| 有测试 | 自由主题对齐：垂直居中 | `topic.alignCenter` |  | Pro |  |
| 有测试 | 自由主题对齐：居右 | `topic.alignRight` |  | Pro |  |
| 有测试 | 自由主题对齐：居上 | `topic.alignTop` |  | Pro |  |
| 有测试 | 自由主题对齐：水平居中 | `topic.alignMiddle` |  | Pro |  |
| 有测试 | 自由主题对齐：居下 | `topic.alignBottom` |  | Pro |  |
| 有测试 | 横向等距分布 | `topic.distributeH` |  | Pro |  |
| 有测试 | 纵向等距分布 | `topic.distributeV` |  | Pro |  |
| 有测试 | 智能辅助线（拖动时对齐提示，可开关） | `topic.smartGuideline` |  | Free |  |
| 有测试 | 选中主题时的「+」添加主题按钮 | `topic.addByButton` |  | Free |  |
| 有测试 | 浮动工具栏（样式、图标、笔记等快捷入口） | `topic.floatingToolbar` |  | Free |  |

### 关系与区域

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 插入联系（关系线） | `rel.add` |  | Free | ⇧⌘R |
| 有测试 | 编辑联系文字 | `rel.editTitle` |  | Free | Space |
| 有测试 | 重设端点位置（控制点复位） | `rel.resetPoints` |  | Free |  |
| 有测试 | 拖动联系控制点/端点 | `rel.dragControlPoint` |  | Free |  |
| 有测试 | 插入外框 | `boundary.add` |  | Free | ⇧⌘B |
| 有测试 | 编辑外框标题 | `boundary.editTitle` |  | Free | Space |
| 有测试 | 调整外框范围（拖动手柄） | `boundary.resize` |  | Free |  |
| 有测试 | 调整概要范围（拖动手柄） | `summary.resize` |  | Free |  |
| 有测试 | 创建专区 | `zone.create` |  | Free | ⌥⌘Z |
| 有测试 | 拖拽创建专区 | `zone.createByDrag` |  | Free |  |
| 有测试 | 从选中主题创建专区 | `zone.fromSelection` |  | Free |  |
| 有测试 | 编辑专区标题 | `zone.editTitle` |  | Free |  |
| 有测试 | 调整专区大小（手柄/宽高数值/锁定比例） | `zone.resize` |  | Free |  |
| 有测试 | 调整专区至合适大小 | `zone.resizeToFit` |  | Free |  |
| 有测试 | 自动调整专区大小 | `zone.autoFit` |  | Free |  |
| 有测试 | 折叠专区 | `zone.fold` |  | Free |  |
| 有测试 | 展开专区 | `zone.unfold` |  | Free |  |
| 有测试 | 复制专区 | `zone.duplicate` |  | Free |  |
| 有测试 | 移除专区（保留内容） | `zone.deleteOnly` |  | Free |  |
| 有测试 | 清空专区内容 | `zone.clearContent` |  | Free |  |
| 有测试 | 专区置于顶层 | `zone.arrangeFront` |  | Free |  |
| 有测试 | 专区置于底层 | `zone.arrangeBack` |  | Free |  |
| 有测试 | 专区上移一层 | `zone.arrangeForward` |  | Free |  |
| 有测试 | 专区下移一层 | `zone.arrangeBackward` |  | Free |  |

### 主题元素

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 插入笔记（富文本） | `insert.note` |  | Free | ⇧⌘N |
| 有测试 | 编辑笔记 / 删除笔记 / 在画布上显示笔记 | `note.edit` |  | Free |  |
| 有测试 | 笔记富文本：粗体/斜体/下划线/无序列表/有序列表/链接 | `note.richText` |  | Free |  |
| 有测试 | 显示当前画布上所有笔记 | `note.displayAll` |  | Free |  |
| 有测试 | 插入标签 | `insert.label` |  | Free | ⇧⌘L |
| 有测试 | 突出相关的主题（按标签） | `label.highlight` |  | Pro |  |
| 有测试 | 删除标签 | `label.delete` |  | Free |  |
| 有测试 | 插入待办事项 | `insert.todo` |  | Pro | ⌥⌘T |
| 有测试 | 标记为完成 | `todo.check` |  | Pro |  |
| 有测试 | 标记为未完成 | `todo.uncheck` |  | Pro |  |
| 有测试 | 标记为取消 | `todo.cancel` |  | Pro |  |
| 有测试 | 移除待办事项 | `todo.remove` |  | Pro |  |
| 有测试 | 插入任务（任务面板） | `insert.task` |  | Pro+ |  |
| 有测试 | 移除任务 | `task.remove` |  | Pro+ |  |
| 有测试 | 任务进度（0–100%） | `task.progress` |  | Pro+ |  |
| 有测试 | 任务优先级 | `task.priority` |  | Pro+ |  |
| 有测试 | 开始日期 / 截止日期 | `task.dates` |  | Pro+ |  |
| 有测试 | 时长（固定 / 自动计算） | `task.duration` |  | Pro+ |  |
| 有测试 | 负责人（创建负责人、邀请协作） | `task.assignee` |  | Pro+ |  |
| 有测试 | 任务依赖（完成到开始/开始到开始/完成到完成/开始到完成；前置/后续） | `task.dependency` |  | Pro+ |  |
| 有测试 | 在主题中显示任务信息 | `task.displayInTopic` |  | Pro+ |  |
| 有测试 | 全局任务设置（跳过非工作日、项目工作日、在导图中隐藏创建者） | `task.globalSettings` |  | Pro+ |  |
| 有测试 | 项目工作日日历（工作日、例外规则：每日/每周/每月/每年、导入日历、保存为日历） | `task.workingDays` |  | Pro+ |  |
| 有测试 | 突出已完成/未完成的任务或待办 | `task.highlight` |  | Pro |  |
| 有测试 | 插入网页链接 | `insert.webLink` |  | Free | ⌘K |
| 有测试 | 网页链接显示方式（图标 / 链接预览 / 嵌入内容） | `link.webDisplayMode` |  | Free |  |
| 有测试 | 刷新链接内容 | `link.refresh` |  | Free |  |
| 有测试 | 重设嵌入尺寸 | `link.resetEmbedSize` |  | Free |  |
| 有测试 | 插入嵌入链接（视频等网页嵌入） | `insert.embedLink` |  | Free |  |
| 有测试 | 插入主题链接（可选同时为目标添加返回链接） | `insert.topicLink` |  | Pro |  |
| 有测试 | 插入本地文件链接 | `insert.fileLink` |  | Pro |  |
| 有测试 | 插入本地文件夹链接 | `insert.folderLink` |  | Pro |  |
| 有测试 | 打开 / 复制 / 编辑 / 移除链接 | `link.open` |  | Free |  |
| 有测试 | 插入附件 | `insert.attachment` |  | Pro |  |
| 有测试 | 移除附件 | `attachment.remove` |  | Pro |  |
| 有测试 | 插入语音备注（录音） | `insert.audioNote` |  | Pro |  |
| 有测试 | 播放语音备注 | `audio.play` |  | Free |  |
| 有测试 | 删除语音备注 | `audio.remove` |  | Free |  |
| 有测试 | 插入标记（标记面板） | `insert.marker` |  | Free |  |
| 有测试 | 按数字标记优先级 1–7 | `marker.priorityByNumber` |  | Free | ⌘1…⌘7 |
| 有测试 | 标记右键：换成同组其他标记 | `marker.change` |  | Free |  |
| 有测试 | 标记的剪切/拷贝/删除 | `marker.copyCut` |  | Free |  |
| 有测试 | 突出相关的主题（按标记） | `marker.highlight` |  | Pro |  |
| 有测试 | 从所有主题上移除该标记 | `marker.removeFromAll` |  | Free |  |
| 有测试 | 自定义标记（导入 png/jpg/svg/xrb、新建/重命名/删除分组、移动） | `marker.custom` |  | Pro+ |  |
| 有测试 | 图例（显示所用标记及说明，可显示/隐藏、移动） | `marker.legend` |  | Free |  |
| 有测试 | 插入贴纸（13 类 468 个） | `insert.sticker` |  | Free（部分 Pro） |  |
| 有测试 | 插入插画（12 类，含搜索） | `insert.illustration` |  | Free（部分 Pro） |  |
| 有测试 | 插入本地图片 | `insert.localImage` |  | Free | ⇧⌘I |
| 有测试 | 修改图片 | `image.change` |  | Free |  |
| 有测试 | 预览图片 | `image.preview` |  | Free |  |
| 有测试 | 向左旋转图片 | `image.rotateLeft` |  | Free |  |
| 有测试 | 重设图片尺寸 | `image.resetSize` |  | Free |  |
| 有测试 | 图片宽 / 高 / 锁定纵横比 | `image.size` |  | Free |  |
| 有测试 | 图片边框颜色/粗细 | `image.border` |  | Free |  |
| 有测试 | 图片阴影 | `image.shadow` |  | Free |  |
| 有测试 | 图片不透明度 | `image.opacity` |  | Free |  |
| 有测试 | 插入方程（LaTeX，带预览） | `insert.equation` |  | Pro |  |
| 有测试 | 调整方程大小 | `equation.resize` |  | Pro |  |
| 有测试 | 编号（见编号分组） | `insert.numbering` | `numbering.setPattern` | Pro |  |
| 有测试 | 网页视频嵌入（播放、缩略图） | `insert.webVideo` |  | Free |  |

### 编号

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 移除编号 | `numbering.none` |  | Pro |  |
| 有测试 | 编号 1.2.3. | `numbering.arabic` | `numbering.setPattern` | Pro |  |
| 有测试 | 编号 A.B.C. | `numbering.alphaUpper` | `numbering.setPattern` | Pro |  |
| 有测试 | 编号 a.b.c. | `numbering.alphaLower` | `numbering.setPattern` | Pro |  |
| 有测试 | 编号 I.II.III. | `numbering.roman` | `numbering.setPattern` | Pro |  |
| 有测试 | 分级编号（如 1、1.1、1.2） | `numbering.tiered` |  | Pro |  |
| 有测试 | 重新开始编号（从所选主题开始新序列） | `numbering.restart` |  | Pro |  |
| 有测试 | 编号样式应用到并列主题 | `numbering.applyToSiblings` |  | Pro |  |

### 文本样式

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 字体 | `text.fontFamily` |  | Free |  |
| 有测试 | 字号 | `text.fontSize` |  | Free |  |
| 有测试 | 加大字体 | `text.fontSizeUp` |  | Free | ⇧⌘. |
| 有测试 | 减小字体 | `text.fontSizeDown` |  | Free | ⇧⌘, |
| 有测试 | 字重/字体样式（常规、细、中等、半粗、粗、特粗及各斜体） | `text.fontWeight` |  | Free |  |
| 有测试 | 粗体 | `text.bold` |  | Free | ⌘B |
| 有测试 | 斜体 | `text.italic` |  | Free | ⌘I |
| 有测试 | 下划线 | `text.underline` |  | Free | ⌘U |
| 有测试 | 删除线 | `text.strikethrough` |  | Free |  |
| 有测试 | 文字颜色（取色） | `text.color` |  | Free |  |
| 有测试 | 文字颜色「跟随分支」（从原 text.color 拆出，文件里怎么记未查） | `text.colorFollowBranch` |  | Free |  |
| 有测试 | 大小写：无 / 全大写 / 全小写 / 首字母大写 | `text.transform` |  | Free |  |
| 有测试 | 文字对齐：左 / 中 / 右 | `text.align` |  | Free |  |
| 有测试 | 中日韩字体（画布级） | `text.cjkFont` |  | Free |  |

### 主题样式

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 快速样式：默认 / 极其重要 / 重要 / 删去 | `style.preset` |  | Free | ⇧⌥0/1/2/3 |
| 有测试 | 主题形状（基础 14 / 高级 13 / 标点 7 / 流程图 15） | `style.shape` |  | Free |  |
| 有测试 | 填充颜色（无填充、取色、透明度） | `style.fillColor` |  | Free |  |
| 有测试 | 填充方式：实线 / 手绘实线 / 手绘斜线 / 手绘细斜线 / 手绘横线 / 手绘细横线 / 无 | `style.fillPattern` |  | Free |  |
| 有测试 | 边框颜色 | `style.borderColor` |  | Free |  |
| 有测试 | 边框粗细 | `style.borderWidth` |  | Free |  |
| 有测试 | 边框样式（实线/虚线/点划线等，含手绘） | `style.borderPattern` |  | Free |  |
| 有测试 | 分支线形状（直角折线/圆角折线/直线/曲线/钝角折线/圆钝角折线/括号线） | `style.branchShape` |  | Free |  |
| 有测试 | 分支线颜色 | `style.branchColor` |  | Free |  |
| 有测试 | 分支线粗细（极细/细/中等/粗/极粗，各带渐细变体） | `style.branchWidth` |  | Free |  |
| 有测试 | 分支线样式（实线/虚线/圆点/点划线/点点划线/手绘实线/手绘虚线） | `style.branchPattern` |  | Free |  |
| 有测试 | 分支线终点样式（箭头 11 种） | `style.branchEndArrow` |  | Free |  |
| 有测试 | 该分支彩虹色 | `style.branchColored` |  | Free（部分配色 Pro） |  |
| 有测试 | 更新样式至所有同级主题 | `style.updateSameLevel` |  | Free |  |
| 有测试 | 更新样式至所有同类主题 | `style.updateSameType` |  | Free | ⌥⌘U |
| 有测试 | 更新样式至所有细分主题 | `style.updateSubtopics` |  | Free |  |
| 有测试 | 网格列数 | `style.grid.columns` |  | Pro |  |
| 有测试 | 网格单元格对齐（左上…右下 9 位） | `style.grid.cellAlign` |  | Pro |  |
| 有测试 | 网格单元格填充 | `style.grid.cellFill` |  | Pro |  |
| 有测试 | 网格单元格边框（样式/颜色/粗细） | `style.grid.cellBorder` |  | Pro |  |
| 有测试 | 矩阵边框：更少边框 / 更多边框（单元格合并） | `style.matrix.borders` |  | Free |  |

### 附属对象样式

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 联系形状（曲线/直线/折线/Z形线/灵活曲线/灵活折线/灵活Z形） | `style.rel.shape` |  | Free |  |
| 有测试 | 联系线颜色/粗细/样式 | `style.rel.line` |  | Free |  |
| 有测试 | 联系起点/终点箭头 | `style.rel.arrows` |  | Free |  |
| 有测试 | 联系文字样式 | `style.rel.text` |  | Free |  |
| 有测试 | 外框形状（9 种） | `style.boundary.shape` |  | Free |  |
| 有测试 | 外框填充色 | `style.boundary.fill` |  | Free |  |
| 有测试 | 外框边框颜色/粗细/样式 | `style.boundary.border` |  | Free |  |
| 有测试 | 外框标题文字样式 | `style.boundary.text` |  | Free |  |
| 有测试 | 概要形状（5 种） | `style.summary.shape` |  | Free |  |
| 有测试 | 概要线颜色/粗细/样式 | `style.summary.line` |  | Free |  |
| 有测试 | 标注形状（圆角矩形/矩形/椭圆） | `style.callout.shape` |  | Free |  |
| 有测试 | 专区填充 | `style.zone.fill` |  | Free |  |
| 有测试 | 专区边框颜色/粗细/样式 | `style.zone.border` |  | Free |  |

### 结构

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 设置主题结构（含方向/布局/样式子选项） | `structure.set` |  | Free |  |
| 有测试 | 继承上级节点结构 | `structure.followParent` |  | Free |  |
| 有测试 | 思维导图（平衡/顺时针/逆时针/不平衡） | `structure.mindMap` |  | Free |  |
| 有测试 | 逻辑图（向右/向左） | `structure.logic` |  | Free |  |
| 有测试 | 括号图（向右/向左） | `structure.brace` |  | Free |  |
| 有测试 | 组织结构图（向下/向上） | `structure.org` |  | Free |  |
| 有测试 | 树形图（向右/向左/两侧平衡/分支左/右对齐，各有自下而上） | `structure.tree` |  | Free |  |
| 有测试 | 时间轴（水平/水平反向/水平离轴/垂直） | `structure.timeline` |  | Free |  |
| 有测试 | 鱼骨图（头向右/头向左） | `structure.fishbone` |  | Free |  |
| 有测试 | 树型表格（标题靠左/标题置顶） | `structure.treeTable` |  | Free |  |
| 有测试 | 矩阵图（行/列） | `structure.matrix` |  | Free |  |
| 有测试 | 网格 | `structure.grid` |  | Pro |  |
| 有测试 | 不平衡导图右侧主分支数（拖动调整） | `structure.unbalancedRightCount` |  | Free |  |

### 画布

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 新画布 | `sheet.new` | `sheet.add` | Free（云端 3 张以上需 Pro+） | ⌥⌘N |
| 有测试 | 重命名画布 | `sheet.rename` |  | Free |  |
| 有测试 | 拷贝画布 | `sheet.copy` |  | Free |  |
| 有测试 | 粘贴画布 | `sheet.paste` |  | Free（云端受限） |  |
| 有测试 | 复制画布 | `sheet.duplicate` |  | Free（云端受限） |  |
| 有测试 | 删除画布 | `sheet.delete` | `sheet.remove` | Free |  |
| 有测试 | 调整画布顺序（拖动标签） | `sheet.move` |  | Free |  |
| 有测试 | 上一张画布 | `sheet.prev` |  | Free | ⇧⌘[ |
| 有测试 | 下一张画布 | `sheet.next` |  | Free | ⇧⌘] |
| 有测试 | 画布背景颜色 | `map.background` |  | Free |  |
| 有测试 | 背景纹理（点阵网格/网格，颜色、不透明度、疏密） | `map.texture` |  | Free |  |
| 有测试 | 画布水印（文字/图片，字体、大小、颜色、不透明度、旋转、缩放、疏密） | `map.watermark` |  | Pro+ |  |
| 有测试 | 全局字体 | `map.globalFont` |  | Free |  |
| 有测试 | 全局分支线粗细（含渐细） | `map.branchLineWidth` |  | Free |  |
| 有测试 | 彩虹分支（开关与配色组） | `map.coloredBranch` |  | Free（部分配色 Pro） |  |
| 有测试 | 主分支线条渐细 | `map.taperedLine` |  | Free |  |
| 有测试 | 紧凑型布局 | `map.compact` |  | Pro |  |
| 有测试 | 平衡导图（自动左右平衡） | `map.balance` |  | Free |  |
| 有测试 | 统一同级主题长度 | `map.uniformLength` |  | Pro |  |
| 有测试 | 分支自由布局 | `map.freeBranch` |  | Free |  |
| 有测试 | 灵活自由主题 | `map.flexibleFloating` |  | Free |  |
| 有测试 | 主题层叠（允许主题互相重叠） | `map.topicOverlap` |  | Free |  |
| 有测试 | 自动着色自由主题 | `map.autoColorFloating` |  | Free |  |
| 有测试 | 联系线颜色跟随主题 | `map.relLineFollowTopic` |  | Free |  |
| 有测试 | 手绘风格（骨架/线条/填充的手绘变体） | `map.handDrawn` |  | Free |  |
| 有测试 | 显示主题数统计（主题数/字数/字符数） | `map.topicCount` |  | Free |  |
| 有测试 | 画布概览（小地图） | `map.overview` |  | Free |  |
| 有测试 | 显示外框标题（风格设置） | `map.showBoundaryTitle` |  | Free |  |
| 有测试 | 显示联系标题（风格设置） | `map.showRelTitle` |  | Free |  |

### 风格

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 骨架（10 类结构共 60 个，含手绘） | `theme.skeleton` |  | Free（部分 Pro） |  |
| 有测试 | 配色方案（经典/缤纷/收藏/我的颜色分组） | `theme.colorTheme` |  | Free（部分 Pro） |  |
| 有测试 | 智能配色方案 | `theme.smartColorTheme` |  | Free |  |
| 有测试 | 新建/编辑/复制配色方案（选 6 色生成） | `theme.createColorTheme` |  | Pro |  |
| 有测试 | 收藏配色方案 | `theme.favoriteColor` |  | Free |  |
| 有测试 | 创建/自定义风格（风格编辑器） | `theme.customTheme` |  | Pro |  |
| 有测试 | 在现有风格基础上创建自定义风格 | `theme.createFromCurrent` |  | Pro |  |
| 有测试 | 查看/切换自定义风格 | `theme.customList` |  | Pro |  |
| 有测试 | 风格编辑器：预览设置、按类别编辑主题/外框/联系/概要样式 | `theme.themeEditor.preview` |  | Pro |  |
| 有测试 | 新建时使用上次的骨架与配色 | `theme.defaultForNew` |  | Free |  |

### 视图

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 思维导图视图 | `view.mindMap` |  | Free |  |
| 有测试 | 大纲视图 | `view.outliner` |  | Free |  |
| 有测试 | 切换导图/大纲 | `view.switchMapOutliner` |  | Free | ⇧⌘M |
| 有测试 | 放大 | `view.zoomIn` |  | Free | ⌘+ |
| 有测试 | 缩小 | `view.zoomOut` |  | Free | ⌘- |
| 有测试 | 实际大小 | `view.actualSize` |  | Free | ⌘0 |
| 有测试 | 适应画布 | `view.fitMap` |  | Free |  |
| 有测试 | 缩放比例输入/选择 | `view.zoomScale` |  | Free |  |
| 有测试 | 仅显示该分支 / 显示全部内容 | `view.showBranchOnly` |  | Pro | ⌘; |
| 有测试 | 折叠/展开细分主题 | `view.toggleFold` | `topic.setFolded` | Free | ⌘/ |
| 有测试 | 折叠/展开所有次级分支 | `view.toggleFoldAll` |  | Free | ⌥⌘/ |
| 有测试 | 折叠/展开到第 1–9 级 | `view.foldToLevel` |  | Free | ⌥⌘1…9 |
| 有测试 | 全屏 | `view.fullScreen` |  | Free | ⌃⌘F |
| 有测试 | 导航面板 - 主题（大纲树导航） | `view.navPanel.topic` |  | Free |  |
| 有测试 | 导航面板 - 笔记（查看所有笔记、搜索笔记） | `view.navPanel.notes` |  | Free |  |
| 有测试 | 导航面板 - 标记和标签（列出并定位） | `view.navPanel.markers` |  | Free |  |
| 有测试 | 主题过滤/高亮（按标签、标记、任务） | `view.filter` |  | Pro |  |
| 有测试 | 格式面板 - 样式 | `view.formatPanel.style` |  | Free | ⌘] |
| 有测试 | 格式面板 - 演说 | `view.formatPanel.pitch` |  | Free |  |
| 有测试 | 格式面板 - 画布 | `view.formatPanel.map` |  | Free |  |
| 有测试 | 格式面板 - 骨架 | `view.formatPanel.skeleton` |  | Free |  |
| 有测试 | 格式面板 - 配色方案 | `view.formatPanel.colorTheme` |  | Free |  |
| 有测试 | 标记面板 | `view.markerPanel` |  | Free |  |
| 有测试 | 贴纸面板 | `view.stickerPanel` |  | Free |  |
| 有测试 | 插画面板 | `view.illustrationPanel` |  | Free |  |
| 有测试 | 工具栏：仅显示图标 / 图标和文字 | `view.toolbarStyle` |  | Free |  |
| 有测试 | 显示/隐藏标签页栏 | `view.tabBar` |  | Free | ⇧⌘T |
| 有测试 | 显示/隐藏画布栏 | `view.sheetBar` |  | Free |  |
| 有测试 | 显示状态栏 | `view.statusBar` |  | Free |  |
| 有测试 | 快速入门（新手模式/提示） | `view.beginnerMode` |  | Free |  |

### 大纲

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 缩进 | `outline.indent` |  | Free | Tab |
| 有测试 | 减少缩进 | `outline.outdent` |  | Free | ⇧Tab |
| 有测试 | 创建新主题 | `outline.createTopic` |  | Free | ↩ |
| 有测试 | 快速删除主题 | `outline.quickDelete` |  | Free |  |
| 有测试 | 向上多选 | `outline.multiSelectUp` |  | Free | ⇧↑ |
| 有测试 | 向下多选 | `outline.multiSelectDown` |  | Free | ⇧↓ |
| 有测试 | 编辑文本（大纲模式） | `outline.editText` | `topic.setTitle` | Free |  |
| 有测试 | 移动到当前主题末尾 | `outline.moveToEnd` |  | Free |  |
| 有测试 | 移动到下个同级主题 | `outline.moveToNextSameLevel` |  | Free |  |
| 有测试 | 大纲中折叠/展开 | `outline.fold` | `topic.setFolded` | Free | ⌘/ |
| 有测试 | 大纲中插入笔记/标签/待办/任务/网页与主题链接/附件/语音/标记/图片/方程 | `outline.insertElements` |  | 同各元素 |  |
| 有测试 | 导出/打印大纲（PDF 选「大纲」） | `outline.exportPrint` |  | Free |  |

### 演说

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 演示（全屏） | `pitch.present` |  | Free（前 5 张） | ⌥⌘P |
| 有测试 | 在窗口中演示 | `pitch.presentWindowed` |  | Free（前 5 张） |  |
| 有测试 | 演说者视图 | `pitch.presenterView` |  | Free（前 5 张） |  |
| 有测试 | 下一步 | `pitch.next` |  | Free | Space/→/↓ |
| 有测试 | 上一步 | `pitch.prev` |  | Free | ←/↑ |
| 有测试 | 跳过当前分支 | `pitch.skipBranch` |  | Free | ⇧→ |
| 有测试 | 返回上一级主题 | `pitch.backParent` |  | Free | ⇧← |
| 有测试 | 退出演说模式 | `pitch.exit` |  | Free | Esc/Q |
| 有测试 | 开启/关闭动效 | `pitch.toggleAnimation` |  | Free | A |
| 有测试 | 显示快捷键 | `pitch.showShortcuts` |  | Free | ? |
| 有测试 | 演说风格（浅色/深色/缤纷童趣/雅致色块/午夜玫瑰/灵动气泡/手绘涂鸦） | `pitch.theme` |  | Free（部分 Pro） |  |
| 有测试 | 幻灯片长宽比（自动/16:9/4:3/9:16/3:4） | `pitch.aspectRatio` |  | Free |  |
| 有测试 | 主题幻灯片：显示/隐藏 | `pitch.topicSlide` |  | Free |  |
| 有测试 | 主题幻灯片图片位置（左/右/上/下/置底） | `pitch.imagePosition` |  | Free |  |
| 有测试 | 列表幻灯片：显示/隐藏 | `pitch.listSlide` |  | Free |  |
| 有测试 | 列表演说方式（逐一出现并钻入/逐一出现/一次性出现） | `pitch.delivery` |  | Free |  |
| 有测试 | 列表幻灯片布局（括号式/要点式/歌词式/鱼骨图/时间轴） | `pitch.layout` |  | Free |  |
| 有测试 | 概要幻灯片：显示/隐藏 | `pitch.summarySlide` |  | Free |  |
| 有测试 | 演说模式预览 | `pitch.preview` |  | Free |  |
| 有测试 | 显示「Presented with xmind」 | `pitch.branding` |  | Free |  |
| 有测试 | 导出演说视频 | `pitch.video` |  | Pro+（官网） |  |

### ZEN

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 进入/退出 ZEN 模式 | `zen.toggle` |  | Free | ⌥⌘F |
| 有测试 | ZEN 外观（原始/浅色/深色/极简白/极简黑） | `zen.appearance` |  | Free（仅默认外观）/Pro |  |
| 有测试 | 显示/隐藏计时器（今日专注） | `zen.timer` |  | Free |  |
| 有测试 | ZEN 中的标记弹层 | `zen.markerPopover` |  | Free |  |
| 有测试 | ZEN 中的样式弹层 | `zen.stylePopover` |  | Free |  |
| 有测试 | ZEN 中查看常用快捷键 | `zen.shortcuts` |  | Free |  |

### 甘特图

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 打开甘特图（独立窗口） | `gantt.open` |  | Free（只读） | ⌥⌘G |
| 有测试 | 在甘特图中编辑任务 | `gantt.edit` |  | Pro+ |  |
| 有测试 | 拖动修改时长 | `gantt.quickEditDuration` |  | Pro+ |  |
| 有测试 | 拖动修改开始日期 | `gantt.quickEditStart` |  | Pro+ |  |
| 有测试 | 通过面板编辑任务 | `gantt.editByPanel` |  | Pro+ |  |
| 有测试 | 串联任务（建立依赖） | `gantt.linkTasks` |  | Pro+ |  |
| 有测试 | 单元格选择移动 / 全选 / 编辑单元格 | `gantt.navigate` |  | Free | 方向键/⌘A/↩ |
| 有测试 | 导出甘特图为 PNG/JPEG | `gantt.exportImage` |  | Pro+ |  |
| 有测试 | 导出甘特图为 PDF | `gantt.exportPdf` |  | Pro+ |  |
| 有测试 | 甘特表格列：任务名称/开始日期/时长/进度/负责人等 | `gantt.columns` |  | Free（只读） |  |
| 有测试 | 汇总任务（由子任务汇总日期，不能有依赖） | `gantt.summaryTask` |  | Pro+ |  |

### 工具

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | Map Shot 截图（画框、长宽比、阴影、拷贝并保存） | `tools.mapShot` |  | Free（受限试用） | ⇧⌘P |
| 有测试 | 合并 Xmind 文件（合并为多张画布或到当前画布，可生成目录画布） | `tools.mergeFiles` |  | Pro |  |
| 有测试 | 快捷键助手（按导图/大纲/演说分页、搜索） | `tools.keyAssist` |  | Free | ⌃⇧/ |
| 有测试 | 隐私打码（生成脱敏副本） | `tools.dataMasking` |  | Free（消耗 AI 点数，推断） |  |
| 有测试 | 快捷输入（全局小窗快速记录，可开机启动） | `tools.quickEntry` |  | Free |  |

### AI

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | Xmind 智能体（对话面板，可读写导图） | `ai.agent` |  | Free（按点数） | ⌘J |
| 有测试 | 智能体讨论模式（只对话不改内容） | `ai.agent.discussion` |  | Free（按点数） |  |
| 有测试 | 智能体灵感模式/心情选择 | `ai.agent.idea` |  | Free（按点数） |  |
| 有测试 | 智能体快速/深度 | `ai.agent.depth` |  | Free（按点数） |  |
| 有测试 | 智能体附件（最多 5 个） | `ai.agent.attachments` |  | Free（按点数） |  |
| 有测试 | 会话管理（新对话/删除会话，每文件最多 50 个） | `ai.agent.sessions` |  | Free |  |
| 有测试 | 连接器（Notion 读写、网页搜索/读取） | `ai.agent.connectors` |  | Free（按点数） |  |
| 有测试 | 确认/撤回智能体改动、反馈 | `ai.agent.review` |  | Free |  |
| 有测试 | 一键生成导图（文本/文件/链接/YouTube；结构；语言） | `ai.createWithAI` |  | Free（按点数） |  |
| 有测试 | AI 工作分解（自动/输入提示） | `ai.workBreakdown` |  | Free（按点数） |  |
| 有测试 | 扩展想法（自动/输入提示） | `ai.growIdeas` |  | Free（按点数） |  |
| 有测试 | AI 生成待办清单 | `ai.todo` |  | Free（按点数） |  |
| 有测试 | 解释（为主题生成解释） | `ai.explain` |  | Free（按点数） |  |
| 有测试 | 使用 AI 生成内容 | `ai.generateContent` |  | Free（按点数） |  |
| 有测试 | 生成配图 / 生成图片 | `ai.illustration` |  | Free（按点数） |  |
| 有测试 | AI 点数查看与购买 | `ai.credits` |  | 不适用 |  |
| 有测试 | 导图精修（自动/输入提示） | `ai.mapRefine` |  | Free（按点数） |  |
| 有测试 | 重新组织（整图或选中主题） | `ai.reorganize` |  | Free（按点数） |  |
| 有测试 | 移除图片背景 | `ai.removeImageBackground` |  | Free（按点数） |  |
| 有测试 | 思考过程面板（复制/加入笔记） | `ai.thinking` |  | Free（按点数） |  |
| 有测试 | Xmind MCP 服务器（给外部 AI 工具用） | `ai.mcp` |  | Free |  |
| 有测试 | Xmind Skill 与 CLI | `ai.cli` |  | Free |  |

### 窗口

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 最小化 | `window.minimize` |  | Free | ⌘M |
| 有测试 | 全部最小化 | `window.minimizeAll` |  | Free | ⌥⌘M |
| 有测试 | 缩放 / 全部缩放（窗口） | `window.zoom` |  | Free |  |
| 有测试 | 填充 / 居中 / 移动与调整大小 / 全屏幕平铺（系统窗口管理） | `window.tile` |  | 不适用 | ⌃F/⌃C 等 |
| 有测试 | 前置全部窗口 | `window.bringAllFront` |  | Free |  |
| 有测试 | 合并所有窗口（成为标签页） | `window.mergeAll` |  | Free |  |
| 有测试 | 切换 Xmind 窗口 | `window.switch` |  | Free | ⌘` |
| 有测试 | 上一个标签页 | `window.prevTab` |  | Free | ⌃⇧Tab |
| 有测试 | 下一个标签页 | `window.nextTab` |  | Free | ⌃Tab |
| 有测试 | 标签页：关闭/关闭其他/移到新窗口 | `window.tabMenu` |  | Free |  |
| 有测试 | 窗口列表（切换到某个打开的文件） | `window.list` |  | Free |  |

### 帮助与账号

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 登录（账号/邮箱/手机号/Google/Apple） | `account.signIn` |  | Free |  |
| 有测试 | 登出账号 | `account.signOut` |  | Free |  |
| 有测试 | 账户资料（当前账号菜单项） | `account.profile` |  | Free |  |
| 有测试 | 兑换礼品卡 | `account.giftCard` |  | 不适用 |  |
| 有测试 | 优惠码 | `account.coupon` |  | 不适用 |  |
| 有测试 | 资讯 | `help.news` |  | Free |  |
| 有测试 | 使用指南 | `help.userGuide` |  | Free |  |
| 有测试 | 反馈（含诊断数据） | `help.feedback` |  | Free |  |
| 有测试 | 最近更新介绍 | `help.whatsNew` |  | Free |  |
| 有测试 | Discord 社区 | `help.discord` |  | Free |  |

### 设置

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 外观：跟随系统/浅色/深色 | `pref.appearance` |  | Free |  |
| 有测试 | 工具栏按钮效果：玻璃/模糊 | `pref.toolbarEffect` |  | Free |  |
| 有测试 | 语言（15 种） | `pref.language` |  | Free |  |
| 有测试 | 一周开始于（跟随系统/周日…周六） | `pref.weekStart` |  | Free |  |
| 有测试 | 打开文件时自动显示 Xmind 智能体 | `pref.autoOpenAgent` |  | Free |  |
| 有测试 | 键入时检查拼写 | `pref.spellCheck` |  | Free |  |
| 有测试 | 进入系统后启动快捷输入 | `pref.quickEntryAtLogin` |  | Free |  |
| 有测试 | 自动安装更新 | `pref.autoUpdate` |  | Free |  |
| 有测试 | 自动发送使用统计 | `pref.usageStats` |  | Free |  |
| 有测试 | 默认缩放级别（50%/80%/100%/120%/150%/200%/300%） | `pref.defaultZoom` |  | Free |  |
| 有测试 | 新建空白导图使用上次的骨架和配色 | `pref.lastTheme` |  | Free |  |
| 有测试 | 始终显示智能辅助线 | `pref.guideline` |  | Free |  |
| 有测试 | 默认中日韩字体 | `pref.cjkFont` |  | Free |  |
| 有测试 | 显示浮动工具栏：始终/再次点击/从不 | `pref.floatingToolbar` |  | Free |  |
| 有测试 | 显示添加主题按钮 | `pref.addTopicButton` |  | Free |  |
| 有测试 | 分享菜单项显示/隐藏、连接印象笔记 | `pref.shareItems` |  | Free |  |
| 有测试 | 日历管理（新建/复制/重命名/删除、工作日、例外） | `pref.calendars` |  | Free |  |
| 有测试 | 自定义快捷键（搜索、录入、冲突提示、全部重设） | `pref.shortcuts` |  | Free |  |
| 有测试 | 在文件中显示水印（试用/免费） | `pref.watermark` |  | 不适用 |  |
| 有测试 | 修改风格时：覆盖/保留自定义设置/每次询问 | `pref.themeChangeAction` |  | Free |  |

### 主页

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 主页：最近文件（列表/栅格视图） | `home.recent` |  | Free |  |
| 有测试 | 主页：模板库（9 组本地模板 + 在线更多模板） | `home.templates` |  | Free（部分 Pro） |  |
| 有测试 | 主页：图库 | `home.library` |  | Free |  |
| 有测试 | 主页：搜索导图与文件夹 | `home.search` |  | Free |  |
| 有测试 | 在访达中显示 / 打开文件所在位置 | `home.openFolder` |  | Free |  |

### 脚本与 Agent

| 状态 | 功能 | 清单项 | 实现 | 原版档位 | 原版快捷键 |
|---|---|---|---|---|---|
| 有测试 | 文档概况 | `doc.stats` |  | 原版没有 |  |
| 有测试 | 读取大纲 | `doc.outline` |  | 原版没有 |  |
| 有测试 | 按文字查找主题 | `doc.search` |  | 原版没有 |  |
| 有测试 | 读取主题详情 | `topic.get` |  | 原版没有 |  |
| 有测试 | 配置开放 AI 模型提供方 | `ai.provider` |  | 原版没有 |  |

# P1 攻坚工作日志 · W1（布局与结构引擎）

工作树：`/Users/a33/.codex/worktrees/p1s1-layout/code/mindmap-rs`，分支 `codex/mindmap-p1-layout`，基线 `6f341675`。
测试命令（私有 target，避免多代理共享缓存竞态）：
`unset CARGO_TARGET_DIR && cargo test -p mm-session --test it --locked p1_layout -- --test-threads 1`

## 批 1 —— commit `e4dc3327`（#337、#347）

- 改前问题：`map.clockwise` 与 `map.anticlockwise` 在引擎里是同一种排法（原版核心没有逆时针分支，
  但审计要求分开）；右侧主分支数（unbalancedRightCount）改了不影响布局。
- 改后实现：`Family::Map` 增加 `clockwise`，逆时针为顺时针绕向的左右镜像翻转
  （延伸行为，引擎注释注明依据）；平衡时右侧数取 n−k、固定 right-number 时保持物理右侧语义。
- 验证证据：`p1_337_clockwise_and_anticlockwise_are_mirrored`（5 个非对称分支，两侧绕向同时成立），
  `p1_337_svg_differs_between_clockwise_and_anticlockwise`（真实 SVG 产物不同），
  `p1_347_right_count_drives_layout_immediately`（count=4/1/0 的侧别、撤销还原、只读拒绝）。

## 批 2 —— commit `14149409`（#341、#342）

- 改前问题：时间轴只有穿轴的水平/竖直变体；`structure.tree` 缺两侧平衡与自下而上变体。
- 改后实现：新增 `Family::OneSidedAxis`（轴上主题中心压轴线、沿轴排开、分支盒防重叠），
  `timeline.horizontal.up/down`；`structure.tree` 新增 `balanced`/`balancedBtt` 变体
  （映射 timeline.vertical(.btt)，即原版「两侧平衡树」结构 ID）。
- 验证证据：`p1_342_timeline_horizontal_up_and_down_hang_children_off_axis`、`p1_341_tree_balanced_variants_alternate_sides`。

## 批 3 —— commit `8b6a4868`（#344、#345、#346，顺带 #335）

- 改前问题：spreadsheet/treetable/grid 8 个结构 ID 全部报「未实现」回退 mindMap。
- 改后实现：`crates/layout/src/table.rs` 表格求解器（docs/format/05 §9-11：跨度1格定宽高、
  跨列差额均摊、x=lw×(c+1)+Σ宽）；矩阵按行/按列（登记列优先的次表头排序、引导表头、
  标签组同列竖直堆叠）、树型表格四变体（rowSpan=子树行数、标题位、叶子补齐）、
  网格（grid-number-of-columns 扩展默认 2、行优先、brainstorming lw=0）。
  `SheetLayout.table_cells` 输出格线几何；表格内部不画连线；`Family::Table` 不产生排位偏移、
  锚点由求解器直写画布坐标。未知结构回退样本换成 org.xmind.ui.ice-cream-pancake（单独说明见 commit）。
- 验证证据：`p1_344/345/346` 三测试全绿；layout 17 项测试全绿（含 38 结构 reachable）。
- 简化（table.rs 文件头如实记录）：矩阵内容格宽按分支盒、跨表格后代自定义结构铺进表格、
  按列矩阵横向排开为推断、便签定宽未强制。

## 批 4 —— commit `b8d6b726`（#277、#280-286）

- 改前问题：编号只持久化扩展字段，布局不生成序号。
- 改后实现：`crates/layout/src/numbering.rs` 按 docs/format/05 §12：父主题下按 pattern 分开计数、
  fixedIndex 重置、罗马上限 3999 超出回退、字母为表格列名式；编号作为前缀横排第一项参与量字
  （右10间隔、宽上限 300 不换行）；`Placed.numbering` 输出全文（含 tiered 父级前缀拼接）与盒内矩形。
- 验证证据：`p1_280`（1./2./3. 连续+位置+加宽）、`p1_281_282_283`（A./a./I. 三模式）、
  `p1_284`（1.1./1.2. tiered）、`p1_285`（restart 后从 1 重数）、`p1_286`（applyToSiblings 后同级 I./II./III.）、
  `p1_277`（30 层 tiered 宽 ≤300）。
- SVG/PNG/文本导出的编号字形绘制依赖 W2 渲染层读取 `Placed.numbering`（W2 规格中「防御性实现」条款）。

## 批 5 —— commit `cfa132f9`（#166、#167）

- 改前问题：children.summary/children.callout 组的主题被 skipped_aux 完全跳过，不参与排版导出。
- 改后实现：tidy 收编两组（折叠仍隐藏）；附属主题不占父主题普通位次（pass1 序数、pass2 排位与
  bounds 均排除）；engine 第三遍后按 docs/format/06 §3.3/§3.4 后处理定位并平移整棵子树——
  概要主题在范围右侧 R+2.5lw+40、垂直居中，输出竖线+尖端括线；标注默认父节点正上方水平居中
  间隔 5、有 position 按偏移、碰撞推开 5（64 轮保护），输出引线。Link 颜色线宽取附属主题样式。
- 验证证据：`p1_167`（右侧/居中/不重叠/括线/SVG 含「小结」/撤销消失）、
  `p1_166`（上方/居中/引线/SVG 含标注文字/只读拒绝）。
- 简化：括线为 angle 简化路径（五种形状差异未实现）、概要分支盒左边用节点盒左边近似、
  标注 position 基准用外盒中心近似形状内缩中心。

## 批 6 —— commit `bf84f972`（#176、#178、#179-182）

- 改前问题：customWidth 只持久化不参与排版；attributedTitle 段样式不参与量字；
  arrangeableLayerOrder 写了但布局不消费（绘制顺序不随 arrange 命令变化）。
- 改后实现：customWidth（上限 3000、整盒宽）驱动二分贪心折行，盒宽恰好等于 customWidth
  （除非内容更宽）；富文本逐段量字（fo:font-size 段级覆盖），`Placed.spans` 输出段文本/矩形/
  字重/颜色；自由主题按 arrangeableLayerOrder 排序入栈，数组末尾最上层最后绘制。
- 验证证据：`p1_176`（盒宽=200±2、折行增高、撤销还原、只读拒绝）、
  `p1_178`（3 段输出、样式进输出、段不重叠）、`p1_179_182`（arrangeFront/Back/Forward/Backward
  改变 nodes 绘制顺序、撤销链、只读拒绝）。
- 简化：换行按字符边界贪心（非词边界）、富文本多段折行未实现、粗体宽度按普通字重量
  （TextMeasurer 无字重能力）、customWidth 的 circle/ellipse 形状修正未实现。

## 最终状态

`cargo test -p mm-layout --locked`：22 项全绿（lib 5 + it 17）。
`cargo test -p mm-session --test it --locked p1_layout`：20 项全绿。
`cargo clippy -p mm-layout -p mm-session --all-targets --locked -- -D warnings`：0 错误。

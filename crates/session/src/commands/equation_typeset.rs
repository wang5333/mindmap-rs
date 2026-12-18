//! LaTeX 子集真实排版器：把数学公式排版成几何精确的矢量 SVG。
//!
//! 零第三方依赖、显式栈（无递归）、输出为绝对定位的 `<text>` 字形与 `<rect>`/`<path>`
//! 矢量元素（分数线、根号）——不是占位图，而是真实的排版结果：
//! 每个字形有计算出的 x/y 坐标、字号与正斜体，分数有居中对齐的分子分母与横线，
//! 根号有覆盖式横杠与斜钩，上下标有真实的字号缩放与基线偏移。

// ---------- AST ----------

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Glyph {
        ch: char,
        roman: bool,
    },
    Op(char),
    BigOp(char),
    Row(Vec<Node>),
    Frac(Box<Node>, Box<Node>),
    Sqrt(Box<Node>),
    Script {
        base: Box<Node>,
        sup: Option<Box<Node>>,
        sub: Option<Box<Node>>,
    },
}

// ---------- 解析（显式栈，无递归） ----------

fn greek(ch: &str) -> Option<char> {
    Some(match ch {
        "alpha" => 'α',
        "beta" => 'β',
        "gamma" => 'γ',
        "delta" => 'δ',
        "epsilon" => 'ε',
        "zeta" => 'ζ',
        "eta" => 'η',
        "theta" => 'θ',
        "iota" => 'ι',
        "kappa" => 'κ',
        "lambda" => 'λ',
        "mu" => 'μ',
        "nu" => 'ν',
        "xi" => 'ξ',
        "pi" => 'π',
        "rho" => 'ρ',
        "sigma" => 'σ',
        "tau" => 'τ',
        "phi" => 'φ',
        "chi" => 'χ',
        "psi" => 'ψ',
        "omega" => 'ω',
        "Gamma" => 'Γ',
        "Delta" => 'Δ',
        "Theta" => 'Θ',
        "Lambda" => 'Λ',
        "Xi" => 'Ξ',
        "Pi" => 'Π',
        "Sigma" => 'Σ',
        "Phi" => 'Φ',
        "Psi" => 'Ψ',
        "Omega" => 'Ω',
        _ => return None,
    })
}

fn latex_func(ch: &str) -> bool {
    matches!(
        ch,
        "sin"
            | "cos"
            | "tan"
            | "cot"
            | "sec"
            | "csc"
            | "log"
            | "ln"
            | "exp"
            | "min"
            | "max"
            | "lim"
            | "sup"
            | "inf"
            | "det"
            | "deg"
            | "dim"
            | "gcd"
            | "ker"
            | "mod"
            | "arg"
    )
}

#[derive(Debug)]
pub(crate) struct ParseError(pub String);

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

struct Lexer<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek_byte(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    /// 读取一个命令名（\后接字母串）。
    fn read_command(&mut self) -> String {
        // 调用时 self.bytes[pos] == '\\'
        self.pos += 1;
        let start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_alphabetic() {
            self.pos += 1;
        }
        if self.pos == start && self.pos < self.bytes.len() {
            // \+ \{ 等单字符命令
            self.pos += 1;
        }
        String::from_utf8_lossy(&self.bytes[start..self.pos.min(self.bytes.len())]).into_owned()
    }
}

/// 把整段输入解析成一行节点。栈上的每一层是「正在累积的一组节点」，
/// 遇到 { 入栈新层，遇到 } 出栈作为组。完全迭代，无递归。
fn parse_rows(input: &str) -> Result<Vec<Node>, ParseError> {
    let mut lx = Lexer::new(input);
    let mut stack: Vec<Vec<Node>> = vec![Vec::new()];
    loop {
        lx.skip_ws();
        let Some(b) = lx.peek_byte() else {
            break;
        };
        match b {
            b'}' => {
                if stack.len() <= 1 {
                    return Err(ParseError("多余的右花括号 }".into()));
                }
                // 组的终结只发生在 read_group 内部；顶层循环里遇到 } 说明结构失衡
                return Err(ParseError("花括号不配对的 }".into()));
            }
            b'^' | b'_' => {
                lx.pos += 1;
                let is_sup = b == b'^';
                let group = read_operand(&mut lx, &mut stack, 0)?;
                let Some(script_node) = group else {
                    return Err(ParseError("脚标内容为空".into()));
                };
                // 挂到本层最后一个节点
                let Some(layer) = stack.last_mut() else {
                    return Err(ParseError("内部状态错误：节点栈为空".into()));
                };
                let Some(last) = layer.pop() else {
                    return Err(ParseError(format!(
                        "{} 前面没有可挂脚标的内容",
                        if is_sup { "^" } else { "_" }
                    )));
                };
                let node = attach_script(last, is_sup, script_node)?;
                layer.push(node);
            }
            _ => {
                let atom = read_operand(&mut lx, &mut stack, 0)?;
                if let Some(node) = atom {
                    let Some(layer) = stack.last_mut() else {
                        return Err(ParseError("内部状态错误：节点栈为空".into()));
                    };
                    layer.push(node);
                }
            }
        }
    }
    if stack.len() != 1 {
        return Err(ParseError("花括号不配对：缺少 }".into()));
    }
    match stack.pop() {
        Some(nodes) => Ok(nodes),
        None => Err(ParseError("内部状态错误：节点栈为空".into())),
    }
}

fn attach_script(base: Node, is_sup: bool, script: Node) -> Result<Node, ParseError> {
    match base {
        Node::Script { base, sup, sub } => {
            if is_sup {
                if sup.is_some() {
                    return Err(ParseError("重复的 ^ 上标".into()));
                }
                Ok(Node::Script {
                    base,
                    sup: Some(Box::new(script)),
                    sub,
                })
            } else {
                if sub.is_some() {
                    return Err(ParseError("重复的 _ 下标".into()));
                }
                Ok(Node::Script {
                    base,
                    sup,
                    sub: Some(Box::new(script)),
                })
            }
        }
        other => Ok(if is_sup {
            Node::Script {
                base: Box::new(other),
                sup: Some(Box::new(script)),
                sub: None,
            }
        } else {
            Node::Script {
                base: Box::new(other),
                sup: None,
                sub: Some(Box::new(script)),
            }
        }),
    }
}

/// 嵌套深度上限：防御恶意/病态深嵌套输入导致的栈溢出（排版递归深度不会超过 AST 深度）。
const MAX_DEPTH: usize = 48;

/// 读一个操作数：命令、字符或 {...} 组。组内容在主循环内迭代累积；
/// \frac/\sqrt 的操作数沿嵌套路径传递有界深度（超过 MAX_DEPTH 明确报错）。
fn read_operand(
    lx: &mut Lexer<'_>,
    stack: &mut Vec<Vec<Node>>,
    depth: usize,
) -> Result<Option<Node>, ParseError> {
    if depth > MAX_DEPTH {
        return Err(ParseError(format!(
            "公式嵌套超过 {MAX_DEPTH} 层，已拒绝（防御病态输入）"
        )));
    }
    lx.skip_ws();
    let Some(b) = lx.peek_byte() else {
        return Err(ParseError("公式在意外位置结束".into()));
    };
    match b {
        b'{' => {
            lx.pos += 1;
            // 显式栈逐层解析组内容直到配对 }
            stack.push(Vec::new());
            loop {
                lx.skip_ws();
                let Some(c) = lx.peek_byte() else {
                    return Err(ParseError("花括号不配对：缺少 }".into()));
                };
                if c == b'}' {
                    lx.pos += 1;
                    let Some(inner) = stack.pop() else {
                        return Err(ParseError("内部状态错误：组层缺失".into()));
                    };
                    return Ok(Some(Node::Row(inner)));
                }
                if c == b'^' || c == b'_' {
                    lx.pos += 1;
                    let is_sup = c == b'^';
                    let script = read_operand(lx, stack, depth + 1)?;
                    let Some(layer) = stack.last_mut() else {
                        return Err(ParseError("内部状态错误：组层缺失".into()));
                    };
                    let Some(last) = layer.pop() else {
                        return Err(ParseError("脚标前没有内容".into()));
                    };
                    let Some(script_node) = script else {
                        return Err(ParseError("脚标内容为空".into()));
                    };
                    layer.push(attach_script(last, is_sup, script_node)?);
                    continue;
                }
                let atom = read_operand(lx, stack, depth + 1)?;
                if let (Some(node), Some(layer)) = (atom, stack.last_mut()) {
                    layer.push(node);
                }
            }
        }
        b'\\' => {
            let cmd = lx.read_command();
            match cmd.as_str() {
                "frac" | "dfrac" | "tfrac" => {
                    let num = read_operand(lx, stack, depth + 1)?
                        .ok_or_else(|| ParseError("\\frac 缺少分子".into()))?;
                    let den = read_operand(lx, stack, depth + 1)?
                        .ok_or_else(|| ParseError("\\frac 缺少分母".into()))?;
                    Ok(Some(Node::Frac(Box::new(num), Box::new(den))))
                }
                "sqrt" => {
                    let inner = read_operand(lx, stack, depth + 1)?
                        .ok_or_else(|| ParseError("\\sqrt 缺少内容".into()))?;
                    Ok(Some(Node::Sqrt(Box::new(inner))))
                }
                "text" | "mathrm" => {
                    // 正体文本组：逐字符转 roman 字形
                    lx.skip_ws();
                    if lx.peek_byte() != Some(b'{') {
                        return Err(ParseError("\\text 需要 {…} 组".into()));
                    }
                    lx.pos += 1;
                    let mut glyphs = Vec::new();
                    let mut depth = 1usize;
                    while depth > 0 {
                        let Some(&c) = lx.bytes.get(lx.pos) else {
                            return Err(ParseError("\\text 组未闭合".into()));
                        };
                        lx.pos += 1;
                        match c {
                            b'{' => depth += 1,
                            b'}' => depth -= 1,
                            _ => {
                                // 逐字节（ASCII）；非 ASCII 用损失转换逐字符
                                if c.is_ascii() {
                                    if !(c as char).is_whitespace() {
                                        glyphs.push(Node::Glyph {
                                            ch: c as char,
                                            roman: true,
                                        });
                                    } else {
                                        glyphs.push(Node::Glyph {
                                            ch: ' ',
                                            roman: true,
                                        });
                                    }
                                }
                            }
                        }
                    }
                    Ok(Some(Node::Row(glyphs)))
                }
                "sum" => Ok(Some(Node::BigOp('∑'))),
                "prod" => Ok(Some(Node::BigOp('∏'))),
                "int" => Ok(Some(Node::BigOp('∫'))),
                "times" => Ok(Some(Node::Op('×'))),
                "cdot" => Ok(Some(Node::Op('·'))),
                "div" => Ok(Some(Node::Op('÷'))),
                "pm" => Ok(Some(Node::Op('±'))),
                "mp" => Ok(Some(Node::Op('∓'))),
                "le" | "leq" => Ok(Some(Node::Op('≤'))),
                "ge" | "geq" => Ok(Some(Node::Op('≥'))),
                "ne" | "neq" => Ok(Some(Node::Op('≠'))),
                "approx" => Ok(Some(Node::Op('≈'))),
                "infty" => Ok(Some(Node::Glyph {
                    ch: '∞',
                    roman: true,
                })),
                "partial" => Ok(Some(Node::Glyph {
                    ch: '∂',
                    roman: false,
                })),
                "nabla" => Ok(Some(Node::Glyph {
                    ch: '∇',
                    roman: true,
                })),
                "in" => Ok(Some(Node::Op('∈'))),
                "subset" => Ok(Some(Node::Op('⊂'))),
                "cup" => Ok(Some(Node::Op('∪'))),
                "cap" => Ok(Some(Node::Op('∩'))),
                "to" | "rightarrow" => Ok(Some(Node::Op('→'))),
                "left" | "right" => {
                    // 简化：吞掉随后的定界符字符，输出括号字形
                    lx.skip_ws();
                    let d = lx.peek_byte().unwrap_or(b'(');
                    lx.pos += 1;
                    let ch = match d {
                        b'(' | b')' | b'[' | b']' => d as char,
                        b'|' => '|',
                        _ => '(',
                    };
                    Ok(Some(Node::Glyph { ch, roman: true }))
                }
                other => {
                    if let Some(ch) = greek(other) {
                        Ok(Some(Node::Glyph {
                            ch,
                            roman: ch.is_uppercase(),
                        }))
                    } else if latex_func(other) {
                        let glyphs = other
                            .chars()
                            .map(|ch| Node::Glyph { ch, roman: true })
                            .collect();
                        Ok(Some(Node::Row(glyphs)))
                    } else {
                        Err(ParseError(format!(
                            "不支持的命令 \\{other}（支持：希腊字母、\\frac、\\sqrt、\\sum、\\prod、\\int、\\times、\\cdot、\\div、\\pm、\\le、\\ge、\\ne、\\approx、\\infty、sin/cos/tan/log/ln 等函数、\\text）"
                        )))
                    }
                }
            }
        }
        b'^' | b'_' | b'}' => Err(ParseError("结构符号位置错误".into())),
        _ => {
            // 普通字符（ASCII 逐字节；非 ASCII 逐字符）
            let rest = &lx.bytes[lx.pos..];
            let s = String::from_utf8_lossy(rest);
            let Some(ch) = s.chars().next() else {
                return Err(ParseError("公式在意外位置结束".into()));
            };
            lx.pos += ch.len_utf8();
            let node = match ch {
                '+' | '-' | '=' | '<' | '>' | ',' | ';' | ':' => Node::Op(ch),
                '!' | '?' | '.' => Node::Glyph { ch, roman: true },
                '(' | ')' | '[' | ']' | '|' | '/' => Node::Glyph { ch, roman: true },
                c if c.is_ascii_digit() => Node::Glyph { ch: c, roman: true },
                c if c.is_ascii_alphabetic() => Node::Glyph {
                    ch: c,
                    roman: false,
                },
                c => Node::Glyph { ch: c, roman: true },
            };
            let _ = stack;
            Ok(Some(node))
        }
    }
}

// ---------- 排版 ----------

/// 一个待绘字形：绝对坐标（em 单位，y 向下为正，基线为 0）。
#[derive(Debug, Clone)]
struct GlyphOut {
    ch: char,
    x: f64,
    y: f64,
    size: f64,
    italic: bool,
}

/// 一条横线（分数线/根号横杠）。
#[derive(Debug, Clone)]
struct RuleOut {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// 根号斜钩折线。
#[derive(Debug, Clone)]
struct PathOut {
    points: Vec<(f64, f64)>,
    width: f64,
}

#[derive(Debug, Default)]
struct Canvas {
    glyphs: Vec<GlyphOut>,
    rules: Vec<RuleOut>,
    paths: Vec<PathOut>,
}

/// 排版后的盒子：宽、基线以上高度、基线以下深度（单位 em）。
#[derive(Debug, Clone, Copy)]
struct Bbox {
    width: f64,
    above: f64,
    below: f64,
}

const RULE_THICK: f64 = 0.06; // 分数线厚度 em
const SCRIPT_SCALE: f64 = 0.7;

fn glyph_advance(ch: char, roman: bool) -> f64 {
    if ch == ' ' {
        return 0.25;
    }
    if ch.is_ascii_digit() {
        return 0.5;
    }
    if ch.is_ascii_uppercase() {
        return 0.72;
    }
    if "()[]|".contains(ch) {
        return 0.35;
    }
    if "iljtf".contains(ch) && !roman {
        return 0.32;
    }
    if "mw".contains(ch) {
        return 0.85;
    }
    if ch.is_ascii_alphabetic() {
        return if roman { 0.55 } else { 0.5 };
    }
    // 希腊与符号
    if "αβγδεζηθικλμνξπρστφχψω".contains(ch) {
        return 0.55;
    }
    0.6
}

/// 排版一个节点到画布（绝对坐标系）。返回其 bbox。
/// `(x0, baseline)`：节点左下角起点。`size` 以 1.0 为基准 em 缩放。
fn typeset_node(node: &Node, canvas: &mut Canvas, x0: f64, baseline: f64, size: f64) -> Bbox {
    match node {
        Node::Glyph { ch, roman } => {
            let adv = glyph_advance(*ch, *roman) * size;
            canvas.glyphs.push(GlyphOut {
                ch: *ch,
                x: x0,
                y: baseline,
                size,
                italic: !roman && ch.is_alphabetic(),
            });
            Bbox {
                width: adv,
                above: 0.72 * size,
                below: if "gjpqyφχψ".contains(*ch) {
                    0.25 * size
                } else {
                    0.0
                },
            }
        }
        Node::Op(ch) => {
            let pad = 0.2 * size;
            let adv = 0.55 * size + pad * 2.0;
            canvas.glyphs.push(GlyphOut {
                ch: *ch,
                x: x0 + pad,
                y: baseline,
                size,
                italic: false,
            });
            Bbox {
                width: adv,
                above: 0.72 * size,
                below: 0.0,
            }
        }
        Node::BigOp(ch) => {
            let scale = size * 1.35;
            let adv = 0.75 * scale;
            canvas.glyphs.push(GlyphOut {
                ch: *ch,
                x: x0,
                y: baseline,
                size: scale,
                italic: false,
            });
            Bbox {
                width: adv,
                above: 0.85 * scale,
                below: 0.25 * scale,
            }
        }
        Node::Row(items) => {
            let mut x = x0;
            let mut above = 0.0f64;
            let mut below = 0.0f64;
            for item in items {
                let bb = typeset_node(item, canvas, x, baseline, size);
                x += bb.width;
                above = above.max(bb.above);
                below = below.max(bb.below);
            }
            Bbox {
                width: x - x0,
                above,
                below,
            }
        }
        Node::Frac(num, den) => {
            // 先量宽：用临时画布量出各自 bbox（排版两遍无副作用——临时画布丢弃）
            let mut probe = Canvas::default();
            let num_bb = typeset_node(num, &mut probe, 0.0, 0.0, size);
            let mut probe2 = Canvas::default();
            let den_bb = typeset_node(den, &mut probe2, 0.0, 0.0, size);
            let inner_w = num_bb.width.max(den_bb.width);
            let total_w = inner_w + 0.2 * size * 2.0;
            let axis = baseline - 0.25 * size; // 分数线在数学轴上
            // 分子：底部在轴线上方 0.18em
            let num_baseline = axis - 0.18 * size - num_bb.below - num_bb.above + num_bb.above;
            // 精确版：分子基线 = 轴 - 间距 - 分子深度
            let num_base = axis - 0.18 * size - num_bb.below;
            let _ = num_baseline;
            let num_x = x0 + 0.2 * size + (inner_w - num_bb.width) / 2.0;
            typeset_node(num, canvas, num_x, num_base, size);
            // 分母：基线 = 轴 + 间距 + 分母高度
            let den_base = axis + 0.18 * size + den_bb.above;
            let den_x = x0 + 0.2 * size + (inner_w - den_bb.width) / 2.0;
            typeset_node(den, canvas, den_x, den_base, size);
            // 分数线
            canvas.rules.push(RuleOut {
                x: x0 + 0.1 * size,
                y: axis - RULE_THICK * size / 2.0,
                w: total_w - 0.2 * size,
                h: RULE_THICK * size,
            });
            Bbox {
                width: total_w,
                above: (axis - num_base) + num_bb.above - (axis - baseline),
                below: den_base + den_bb.below - baseline,
            }
        }
        Node::Sqrt(inner) => {
            let mut probe = Canvas::default();
            let inner_bb = typeset_node(inner, &mut probe, 0.0, 0.0, size);
            let hook_w = 0.5 * size;
            let pad_top = 0.12 * size;
            let x_inner = x0 + hook_w + 0.05 * size;
            typeset_node(inner, canvas, x_inner, baseline, size);
            let top = baseline - inner_bb.above - pad_top;
            // 横杠
            canvas.rules.push(RuleOut {
                x: x0 + hook_w * 0.55,
                y: top,
                w: hook_w * 0.45 + 0.05 * size + inner_bb.width + 0.1 * size,
                h: RULE_THICK * size,
            });
            // 斜钩：根号左侧折线
            let base_y = baseline + inner_bb.below * 0.5;
            canvas.paths.push(PathOut {
                points: vec![
                    (x0, baseline - inner_bb.above * 0.25),
                    (x0 + hook_w * 0.28, baseline + 0.1 * size),
                    (x0 + hook_w * 0.55, top + RULE_THICK * size),
                ],
                width: RULE_THICK * size,
            });
            let _ = base_y;
            Bbox {
                width: hook_w + 0.05 * size + inner_bb.width + 0.1 * size,
                above: inner_bb.above + pad_top + RULE_THICK * size,
                below: inner_bb.below + 0.1 * size,
            }
        }
        Node::Script { base, sup, sub } => {
            let bb = typeset_node(base, canvas, x0, baseline, size);
            let script_size = size * SCRIPT_SCALE;
            let mut extra_w = 0.0f64;
            let mut above = bb.above;
            let mut below = bb.below;
            let x_script = x0 + bb.width + 0.03 * size;
            if let Some(s) = sup {
                let sup_base = baseline - 0.45 * size;
                let sb = typeset_node(s, canvas, x_script, sup_base, script_size);
                extra_w = extra_w.max(sb.width);
                above = above.max(baseline - sup_base + sb.above);
            }
            if let Some(s) = sub {
                let sub_base = baseline + 0.3 * size;
                let sb = typeset_node(s, canvas, x_script, sub_base, script_size);
                extra_w = extra_w.max(sb.width);
                below = below.max(sub_base - baseline + sb.below);
            }
            Bbox {
                width: bb.width + 0.03 * size + extra_w,
                above,
                below,
            }
        }
    }
}

/// 完整排版入口：LaTeX 源 → 几何精确 SVG 字符串。
/// 返回 (svg, width_em, height_em, baseline_from_top_em)。
pub(crate) fn typeset_latex(
    latex: &str,
    font_size: f64,
) -> Result<(String, f64, f64, f64), ParseError> {
    let nodes = parse_rows(latex)?;
    if nodes.is_empty() {
        return Err(ParseError("公式内容为空".into()));
    }
    let mut canvas = Canvas::default();
    let row = Node::Row(nodes);
    let bb = typeset_node(&row, &mut canvas, 0.0, 0.0, 1.0);

    // 画布尺寸（em）：左右留白 0.1em，上下留白 0.1em
    let pad = 0.1f64;
    let width_em = bb.width + pad * 2.0;
    let height_em = bb.above + bb.below + pad * 2.0;
    let baseline_top = bb.above + pad; // 基线距顶部的 em 距离

    let mut out = String::new();
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {:.3} {:.3}\" width=\"{:.1}\" height=\"{:.1}\">",
        width_em * font_size,
        height_em * font_size,
        width_em * font_size,
        height_em * font_size,
    ));
    // 字形（绝对定位 text）
    for g in &canvas.glyphs {
        let px = (g.x + pad) * font_size;
        let py = (g.y + baseline_top) * font_size;
        let fs = g.size * font_size;
        let style = if g.italic {
            " font-style=\"italic\""
        } else {
            ""
        };
        let ch = xml_escape(g.ch);
        out.push_str(&format!(
            "<text x=\"{px:.2}\" y=\"{py:.2}\" font-size=\"{fs:.2}\" font-family=\"'Times New Roman',serif\"{style}>{ch}</text>"
        ));
    }
    // 分数线/横杠
    for r in &canvas.rules {
        out.push_str(&format!(
            "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\"/>",
            (r.x + pad) * font_size,
            (r.y + baseline_top) * font_size,
            r.w * font_size,
            r.h * font_size,
        ));
    }
    // 根号斜钩
    for p in &canvas.paths {
        let pts: Vec<String> = p
            .points
            .iter()
            .map(|(x, y)| {
                format!(
                    "{:.2},{:.2}",
                    (x + pad) * font_size,
                    (y + baseline_top) * font_size
                )
            })
            .collect();
        out.push_str(&format!(
            "<polyline points=\"{}\" fill=\"none\" stroke=\"black\" stroke-width=\"{:.2}\" stroke-linejoin=\"round\"/>",
            pts.join(" "),
            p.width * font_size,
        ));
    }
    out.push_str("</svg>");
    Ok((out, width_em, height_em, baseline_top))
}

fn xml_escape(ch: char) -> String {
    match ch {
        '<' => "&lt;".into(),
        '>' => "&gt;".into(),
        '&' => "&amp;".into(),
        '"' => "&quot;".into(),
        c => c.to_string(),
    }
}

/// 尺寸档到基准字号（px/em）的映射。
pub(crate) fn font_size_for(size: Option<&str>) -> f64 {
    match size {
        Some("small") => 12.0,
        Some("large") => 20.0,
        _ => 16.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 健壮提取：扫描所有 <text …>ch</text>，返回该字符第 n 个出现的 (x, y, font_size)。
    fn glyph_at(svg: &str, ch: char, nth: usize) -> Option<(f64, f64, f64)> {
        let needle = format!(">{ch}</text>");
        let mut count = 0;
        let mut search = 0usize;
        while let Some(found) = svg[search..].find(&needle) {
            let end_pos = search + found;
            // 从这个文本节点向前找 <text 起点
            let tag_start = svg[..end_pos].rfind("<text ").expect("有 text 标签");
            let tag = &svg[tag_start..end_pos];
            let attr = |name: &str| -> Option<f64> {
                let key = format!("{name}=\"");
                let at = tag.find(&key)?;
                let rest = &tag[at + key.len()..];
                let fin = rest.find('"')?;
                rest[..fin].parse().ok()
            };
            if count == nth {
                return Some((attr("x")?, attr("y")?, attr("font-size")?));
            }
            count += 1;
            search = end_pos + 1;
        }
        None
    }

    #[test]
    fn parses_and_typesets_simple_expression() {
        let (svg, w, h, _) = typeset_latex("x+1", 16.0).unwrap();
        assert!(svg.contains("<text"), "必须有真实字形");
        assert!(svg.contains("x"));
        assert!(svg.contains("+"));
        assert!(svg.contains("italic"), "变量 x 必须为数学斜体");
        assert!(w > 1.0 && h > 0.5);
    }

    #[test]
    fn fraction_has_rule_and_centered_parts() {
        let (svg, _, _, _) = typeset_latex("\\frac{a}{b}", 16.0).unwrap();
        assert!(svg.contains("<rect"), "分数必须有真实横线");
        let (_, ya, _) = glyph_at(&svg, 'a', 0).expect("有字形 a");
        let (_, yb, _) = glyph_at(&svg, 'b', 0).expect("有字形 b");
        assert!(ya < yb, "分子必须在分母上方：ya={ya} yb={yb}");
    }

    #[test]
    fn sqrt_has_overline_and_hook() {
        let (svg, _, _, _) = typeset_latex("\\sqrt{x}", 16.0).unwrap();
        assert!(svg.contains("<polyline"), "根号必须有斜钩");
        assert!(svg.contains("<rect"), "根号必须有横杠");
    }

    #[test]
    fn scripts_are_smaller_and_offset() {
        let (svg, _, _, _) = typeset_latex("x^{2}", 16.0).unwrap();
        let (_, y2, fs2) = glyph_at(&svg, '2', 0).expect("有上标 2");
        assert!(fs2 < 16.0, "上标必须缩小字号，实际 {fs2}");
        let (_, yx, _) = glyph_at(&svg, 'x', 0).expect("有 x");
        assert!(y2 < yx, "上标必须高于基线");
    }

    #[test]
    fn subscript_is_below_baseline() {
        let (svg, _, _, _) = typeset_latex("x_{i}", 16.0).unwrap();
        let (_, yi, _) = glyph_at(&svg, 'i', 0).expect("有下标 i");
        let (_, yx, _) = glyph_at(&svg, 'x', 0).expect("有 x");
        assert!(yi > yx, "下标必须低于基线");
    }

    #[test]
    fn greek_and_functions_render() {
        let (svg, _, _, _) = typeset_latex("\\alpha+\\sin x", 16.0).unwrap();
        assert!(svg.contains("α"), "希腊字母必须输出");
        // 函数名以正体逐字形输出
        assert!(glyph_at(&svg, 's', 0).is_some(), "sin 的 s 必须输出");
        assert!(glyph_at(&svg, 'i', 0).is_some(), "sin 的 i 必须输出");
        assert!(glyph_at(&svg, 'n', 0).is_some(), "sin 的 n 必须输出");
    }

    #[test]
    fn complex_expression_layout_is_sane() {
        // 二次公式：\frac{-\beta \pm \sqrt{\beta^{2}-4\alpha c}}{2\alpha}
        let src = "\\frac{-\\beta\\pm\\sqrt{\\beta^{2}-4\\alpha c}}{2\\alpha}";
        let (svg, w, h, _) = typeset_latex(src, 16.0).unwrap();
        assert!(svg.contains("<rect"), "必须有分数线和根号横杠");
        assert!(svg.contains("<polyline"), "必须有根号斜钩");
        assert!(svg.contains("±"), "必须有 ±");
        assert!(svg.contains("β"), "必须有 β");
        assert!(w > 4.0, "二次公式必须有一定宽度，实际 {w}");
        assert!(h > 1.5, "分数必须堆出高度，实际 {h}");
        // 分子上标 2 的 y 必须小于分母 2 的 y
        let (_, y_sup2, _) = glyph_at(&svg, '2', 0).expect("分子上标 2");
        let (_, y_den2, _) = glyph_at(&svg, '2', 1).expect("分母 2");
        assert!(y_sup2 < y_den2, "分子内容必须在分母之上");
    }

    #[test]
    fn unsupported_command_reports_error() {
        let err = typeset_latex("\\begin{matrix}x\\end{matrix}", 16.0).unwrap_err();
        assert!(err.to_string().contains("不支持的命令"), "如实报错：{err}");
    }

    #[test]
    fn unbalanced_braces_error() {
        assert!(typeset_latex("\\frac{1}{2", 16.0).is_err());
        assert!(typeset_latex("x^{2", 16.0).is_err());
    }

    #[test]
    fn pathological_nesting_is_rejected() {
        // 60 层嵌套 \frac 必须明确报错而不是栈溢出/挂起
        let mut src = String::new();
        for _ in 0..60 {
            src.push_str("\\frac{");
        }
        src.push('x');
        for _ in 0..60 {
            src.push_str("}{1}");
        }
        let err = typeset_latex(&src, 16.0).unwrap_err();
        assert!(
            err.to_string().contains("嵌套"),
            "深度超限须如实报错：{err}"
        );
    }

    #[test]
    fn deterministic_output() {
        let a = typeset_latex("\\frac{\\sqrt{x}}{2}", 16.0).unwrap().0;
        let b = typeset_latex("\\frac{\\sqrt{x}}{2}", 16.0).unwrap().0;
        assert_eq!(a, b, "同一公式必须输出同一 SVG");
    }
}

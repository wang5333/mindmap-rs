//! 和原版并排对比。
//!
//! 原版 Xmind 保存文件时会在包里放一张自己渲染的缩略图
//! （`Thumbnails/thumbnail.png`）。这里把它当作近似的标准答案：对样本库里每份
//! 原版文件，把缩略图和我们的渲染左右拼成一张图，输出到 `tmp/compare/`。
//!
//! 局限：缩略图分辨率低，只能核对颜色、形状和大致布局，核对不了字体、
//! 间距的精确数值；缩略图画的是保存时正在看的那张画布，通常是第一张。

use crate::Result;
use mm_session::{Args, Session};
use resvg::tiny_skia::{
    Color, FilterQuality, Paint, Pixmap, PixmapPaint, Rect as SkRect, Transform,
};
use resvg::usvg;
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const THUMBNAIL: &str = "Thumbnails/thumbnail.png";
const PANEL_W: u32 = 900;
const PANEL_H: u32 = 640;
const HEADER_H: u32 = 40;
const GAP: u32 = 8;
/// 我们的渲染最多放大到这个倍数，小图不至于糊成一片。
const MAX_SCALE: f32 = 2.0;

struct Row {
    name: String,
    source: String,
    thumbnail: Option<(u32, u32)>,
    ours: Option<(f32, f32)>,
    notes: Vec<String>,
}

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let mut out_dir = root.join("tmp/compare");
    let mut sheet: Option<u64> = None;
    let mut extra = Vec::new();
    let mut only_extra = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--out" => out_dir = PathBuf::from(iter.next().ok_or("--out 后面要跟目录")?),
            "--sheet" => sheet = Some(iter.next().ok_or("--sheet 后面要跟序号")?.parse()?),
            "--only" => only_extra = true,
            other if other.starts_with("--") => return Err(format!("不认识的选项 {other}").into()),
            other => extra.push(PathBuf::from(other)),
        }
    }

    let mut files = Vec::new();
    if !only_extra {
        let corpus = root.join("corpus");
        let manifest: Value =
            serde_json::from_slice(&std::fs::read(corpus.join("manifest.json"))?)?;
        for entry in manifest["files"].as_array().into_iter().flatten() {
            if entry["origin"] == "xmind-app"
                && let Some(path) = entry["path"].as_str()
            {
                files.push(corpus.join(path));
            }
        }
    }
    for path in extra {
        if path.is_dir() {
            let mut inside: Vec<PathBuf> = std::fs::read_dir(&path)?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "xmind"))
                .collect();
            inside.sort();
            files.extend(inside);
        } else {
            files.push(path);
        }
    }
    if files.is_empty() {
        return Err("没有可对比的文件：样本库里没有原版样本，也没有另外指定文件".into());
    }

    std::fs::create_dir_all(&out_dir)?;
    let fonts = usvg::FontdbResolver::system();
    let mut rows = Vec::new();
    for path in &files {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut row = Row {
            name: name.clone(),
            source: path.display().to_string(),
            thumbnail: None,
            ours: None,
            notes: Vec::new(),
        };
        match compare_one(path, sheet, &out_dir, &fonts, &mut row) {
            Ok(()) => println!("✓ {name}"),
            Err(error) => {
                println!("✗ {name}：{error}");
                row.notes.push(format!("失败：{error}"));
            }
        }
        rows.push(row);
    }

    std::fs::write(out_dir.join("index.html"), index_html(&rows))?;
    let with_thumbnail = rows.iter().filter(|r| r.thumbnail.is_some()).count();
    println!(
        "\n共 {} 份，其中 {} 份带原版缩略图。并排图和 index.html 在 {}",
        rows.len(),
        with_thumbnail,
        out_dir.display()
    );
    println!("  缩略图分辨率低，只能核对颜色、形状和大致布局。");
    Ok(())
}

fn compare_one(
    path: &Path,
    sheet: Option<u64>,
    out_dir: &Path,
    fonts: &usvg::FontdbResolver,
    row: &mut Row,
) -> Result<()> {
    let mut session = Session::open(path).map_err(|e| e.to_string())?;
    let thumbnail = match session.package().entry_bytes(THUMBNAIL) {
        Ok(Some(bytes)) => match Pixmap::decode_png(&bytes) {
            Ok(pixmap) => Some(pixmap),
            Err(error) => {
                row.notes.push(format!("缩略图解不开：{error}"));
                None
            }
        },
        _ => {
            row.notes.push("文件里没有缩略图".into());
            None
        }
    };
    row.thumbnail = thumbnail.as_ref().map(|p| (p.width(), p.height()));

    let svg_path = out_dir.join(format!("{}.svg", row.name));
    let mut call = Args::new();
    call.insert("path".into(), json!(svg_path.display().to_string()));
    call.insert("overwrite".into(), json!(true));
    if let Some(sheet) = sheet {
        call.insert("sheet".into(), json!(sheet));
    }
    let result = session
        .run("file.export.svg", &call)
        .map_err(|e| e.to_string())?;
    if let Some(structure) = result["unsupportedStructure"].as_str() {
        row.notes
            .push(format!("结构 {structure} 没实现，按思维导图排的"));
    }
    if let Some(skipped) = result["skippedTopics"].as_u64().filter(|n| *n > 0) {
        row.notes.push(format!("{skipped} 个附属主题没画"));
    }

    let resolvers = usvg::Resolvers {
        font: fonts,
        ..usvg::Resolvers::default()
    };
    let tree = usvg::Tree::from_data(
        &std::fs::read(&svg_path)?,
        &usvg::Options::default(),
        &resolvers,
    )?;
    let size = tree.size();
    row.ours = Some((size.width(), size.height()));

    let width = PANEL_W * 2 + GAP;
    let mut canvas = Pixmap::new(width, HEADER_H + PANEL_H).ok_or("画布尺寸无效")?;
    canvas.fill(Color::from_rgba8(0x2b, 0x2b, 0x2b, 0xff));

    let left = match &row.thumbnail {
        Some((w, h)) => format!("原版缩略图 {w}×{h}"),
        None => "原版缩略图：没有".into(),
    };
    let right = format!("我们的渲染 {:.0}×{:.0}", size.width(), size.height());
    draw_header(&mut canvas, &row.name, &left, &right, &resolvers)?;

    for x in [0, PANEL_W + GAP] {
        let mut paint = Paint::default();
        paint.set_color(Color::WHITE);
        if let Some(rect) =
            SkRect::from_xywh(x as f32, HEADER_H as f32, PANEL_W as f32, PANEL_H as f32)
        {
            canvas.fill_rect(rect, &paint, Transform::identity(), None);
        }
    }

    if let Some(thumbnail) = &thumbnail {
        let (scale, dx, dy) = fit(
            thumbnail.width() as f32,
            thumbnail.height() as f32,
            f32::MAX,
        );
        let paint = PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..PixmapPaint::default()
        };
        canvas.draw_pixmap(
            0,
            0,
            thumbnail.as_ref(),
            &paint,
            Transform::from_scale(scale, scale).post_translate(dx, HEADER_H as f32 + dy),
            None,
        );
    }

    let (scale, dx, dy) = fit(size.width(), size.height(), MAX_SCALE);
    let mut ours = Pixmap::new(PANEL_W, PANEL_H).ok_or("画布尺寸无效")?;
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale).post_translate(dx, dy),
        &mut ours.as_mut(),
    );
    canvas.draw_pixmap(
        (PANEL_W + GAP) as i32,
        HEADER_H as i32,
        ours.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );

    canvas.save_png(out_dir.join(format!("{}.png", row.name)))?;
    Ok(())
}

/// 把 w×h 的图等比放进一格里并居中，返回缩放倍数和偏移。
fn fit(w: f32, h: f32, max_scale: f32) -> (f32, f32, f32) {
    let scale = (PANEL_W as f32 / w.max(1.0))
        .min(PANEL_H as f32 / h.max(1.0))
        .min(max_scale);
    (
        scale,
        (PANEL_W as f32 - w * scale) / 2.0,
        (PANEL_H as f32 - h * scale) / 2.0,
    )
}

fn draw_header(
    canvas: &mut Pixmap,
    name: &str,
    left: &str,
    right: &str,
    resolvers: &usvg::Resolvers,
) -> Result<()> {
    let width = PANEL_W * 2 + GAP;
    let mut svg = String::new();
    let _ = write!(
        svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{HEADER_H}" font-family="'PingFang SC', 'Microsoft YaHei', sans-serif" font-size="18" fill="#ffffff"><text x="12" y="26">{}　·　{}</text><text x="{}" y="26">{}</text></svg>"##,
        escape(left),
        escape(name),
        PANEL_W + GAP + 12,
        escape(right),
    );
    let tree = usvg::Tree::from_data(svg.as_bytes(), &usvg::Options::default(), resolvers)?;
    resvg::render(&tree, Transform::identity(), &mut canvas.as_mut());
    Ok(())
}

fn index_html(rows: &[Row]) -> String {
    let mut out = String::from(
        "<!doctype html><meta charset=\"utf-8\"><title>和原版并排对比</title>\
         <style>body{font-family:system-ui,'PingFang SC',sans-serif;background:#1e1e1e;color:#ddd;margin:24px}\
         img{max-width:100%;display:block;margin:8px 0 4px}h2{font-size:16px;margin:28px 0 0}\
         p{margin:2px 0;color:#aaa;font-size:13px}</style>\
         <h1>和原版并排对比</h1>\
         <p>左边是文件里原版渲染的缩略图，右边是我们的渲染。缩略图分辨率低，只能核对颜色、形状和大致布局。</p>",
    );
    for row in rows {
        let _ = write!(
            out,
            "<h2>{}</h2><p>{}</p>",
            escape(&row.name),
            escape(&row.source)
        );
        if !row.notes.is_empty() {
            let _ = write!(out, "<p>注意：{}</p>", escape(&row.notes.join("；")));
        }
        if row.ours.is_some() {
            let _ = write!(out, "<img src=\"{}.png\">", escape(&row.name));
        }
    }
    out
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

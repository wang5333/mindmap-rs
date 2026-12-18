//! 演说视频纯 Rust 编码器：将每页演说幻灯片渲染为真实 JPEG 帧并封装为
//! 标准 ISO BMFF / QuickTime `.mp4`（`ftyp` + `mdat` + `moov`，Photo-JPEG 视频轨）。
//! 零外部命令依赖，macOS / Windows 离线均可产出可被 QuickTime、VLC、FFmpeg 解码播放的真实视频。

use crate::raster::{RasterFormat, svg_to_raster};
use std::fmt::Write;

const FONT: &str = "system-ui, 'PingFang SC', 'Microsoft YaHei', sans-serif";

/// 单页演说幻灯片数据。
#[derive(Clone, Debug)]
pub struct PitchSlide {
    pub index: usize,
    pub title: String,
    pub depth: usize,
    pub note: String,
    pub bullets: Vec<String>,
}

/// 将演说幻灯片序列渲染并封装为可播放的 `.mp4`（ISO BMFF / Photo-JPEG 视频轨）。
/// 返回 `(mp4字节, 宽, 高)`。
pub fn render_pitch_mp4(
    slides: &[PitchSlide],
    theme: &str,
    aspect_ratio: &str,
    seconds_per_slide: u32,
    fps: u32,
) -> Result<(Vec<u8>, u32, u32), String> {
    if slides.is_empty() {
        return Err("没有可导出的演说页面".into());
    }
    let (width, height) = match aspect_ratio {
        "4:3" => (960u32, 720u32),
        "9:16" => (720u32, 1280u32),
        _ => (1280u32, 720u32), // 默认 16:9
    };

    let mut frames: Vec<Vec<u8>> = Vec::with_capacity(slides.len());
    let total = slides.len();
    for slide in slides {
        let svg = render_slide_svg(slide, total, theme, width, height);
        let (jpeg, _, _) = svg_to_raster(&svg, RasterFormat::Jpeg)?;
        frames.push(jpeg);
    }

    let timescale = fps.clamp(1, 60);
    let sample_duration = seconds_per_slide.max(1).saturating_mul(timescale);
    let mp4 = mux_mjpeg_mp4(&frames, width, height, timescale, sample_duration)?;
    Ok((mp4, width, height))
}

fn render_slide_svg(slide: &PitchSlide, total: usize, theme: &str, w: u32, h: u32) -> String {
    let dark = matches!(theme, "dark" | "midnight" | "pitchDark" | "charcoal");
    let (bg, panel, title_color, body_color, accent, muted) = if dark {
        (
            "#0f172a", "#1e293b", "#f8fafc", "#cbd5e1", "#38bdf8", "#94a3b8",
        )
    } else {
        (
            "#f8fafc", "#ffffff", "#0f172a", "#334155", "#2563eb", "#64748b",
        )
    };

    let pad_x = (w as f32 * 0.08).round();
    let card_x = pad_x;
    let card_y = (h as f32 * 0.12).round();
    let card_w = (w as f32 - pad_x * 2.0).round();
    let card_h = (h as f32 * 0.74).round();
    let progress_w = (w as f32 * ((slide.index + 1) as f32 / total.max(1) as f32)).round();

    let mut svg = String::with_capacity(2048);
    let _ = write!(
        svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" font-family="{FONT}">"##
    );
    let _ = write!(svg, r##"<rect width="{w}" height="{h}" fill="{bg}"/>"##);
    // 顶部进度条
    let _ = write!(
        svg,
        r##"<rect x="0" y="0" width="{progress_w:.0}" height="8" fill="{accent}"/>"##
    );
    // 主幻灯片卡片
    let _ = write!(
        svg,
        r##"<rect x="{card_x:.0}" y="{card_y:.0}" width="{card_w:.0}" height="{card_h:.0}" rx="20" fill="{panel}" stroke="{accent}" stroke-opacity="0.25" stroke-width="2"/>"##
    );
    // 层级徽章
    let badge = if slide.depth == 0 {
        "主题封面".to_string()
    } else {
        format!("第 {} 层要点", slide.depth)
    };
    let text_x = card_x + 56.0;
    let _ = write!(
        svg,
        r##"<text x="{text_x:.0}" y="{:.0}" font-size="20" font-weight="600" fill="{accent}">{badge}</text>"##,
        card_y + 62.0
    );
    // 幻灯片主标题
    let title_size = if slide.depth == 0 { 52 } else { 42 };
    let title_y = card_y + 132.0;
    let _ = write!(
        svg,
        r##"<text x="{text_x:.0}" y="{title_y:.0}" font-size="{title_size}" font-weight="700" fill="{title_color}">{}</text>"##,
        crate::escape(&slide.title)
    );
    // 子要点列表
    let mut cur_y = title_y + 64.0;
    for bullet in slide.bullets.iter().take(6) {
        if cur_y > card_y + card_h - 90.0 {
            break;
        }
        let _ = write!(
            svg,
            r##"<circle cx="{:.0}" cy="{:.0}" r="5" fill="{accent}"/><text x="{:.0}" y="{:.0}" font-size="26" fill="{body_color}">{}</text>"##,
            text_x + 8.0,
            cur_y - 8.0,
            text_x + 26.0,
            cur_y,
            crate::escape(bullet)
        );
        cur_y += 46.0;
    }
    // 演讲备注
    if !slide.note.trim().is_empty() {
        let note_y = (card_y + card_h - 46.0).max(cur_y + 20.0);
        let _ = write!(
            svg,
            r##"<text x="{text_x:.0}" y="{note_y:.0}" font-size="20" fill="{muted}">备注：{}</text>"##,
            crate::escape(slide.note.trim())
        );
    }
    // 右下角页码
    let _ = write!(
        svg,
        r##"<text x="{:.0}" y="{:.0}" font-size="20" fill="{muted}" text-anchor="end">{} / {total}</text>"##,
        w as f32 - pad_x,
        h as f32 - 36.0,
        slide.index + 1
    );
    svg.push_str("</svg>");
    svg
}

/// 纯 Rust ISO BMFF / QuickTime `.mp4` 封装器（Photo-JPEG `jpeg` 视频轨）。
fn mux_mjpeg_mp4(
    frames: &[Vec<u8>],
    width: u32,
    height: u32,
    timescale: u32,
    sample_duration: u32,
) -> Result<Vec<u8>, String> {
    let total_duration = (frames.len() as u64)
        .checked_mul(u64::from(sample_duration))
        .and_then(|d| u32::try_from(d).ok())
        .ok_or_else(|| "视频总时长超出 32 位范围".to_string())?;
    let w16 = u16::try_from(width).map_err(|_| "视频宽度越界".to_string())?;
    let h16 = u16::try_from(height).map_err(|_| "视频高度越界".to_string())?;

    // 1. 构造 ftyp box
    let mut ftyp_body = Vec::new();
    ftyp_body.extend_from_slice(b"mp42");
    ftyp_body.extend_from_slice(&0u32.to_be_bytes());
    ftyp_body.extend_from_slice(b"mp42");
    ftyp_body.extend_from_slice(b"isom");
    ftyp_body.extend_from_slice(b"qt  ");
    let ftyp = make_box(b"ftyp", &ftyp_body);

    // 2. 构造 mdat box 并记录每帧绝对偏移
    let mdat_payload_offset = ftyp.len() + 8;
    let mut mdat_body = Vec::new();
    let mut offsets: Vec<u32> = Vec::with_capacity(frames.len());
    let mut sizes: Vec<u32> = Vec::with_capacity(frames.len());
    for frame in frames {
        let abs_off = u32::try_from(mdat_payload_offset + mdat_body.len())
            .map_err(|_| "视频体积超过 4 GiB 限制".to_string())?;
        let sz = u32::try_from(frame.len()).map_err(|_| "单帧字节数越界".to_string())?;
        offsets.push(abs_off);
        sizes.push(sz);
        mdat_body.extend_from_slice(frame);
    }
    let mdat = make_box(b"mdat", &mdat_body);

    // 3. 构造 moov box（mvhd + trak）
    let mvhd = build_mvhd(timescale, total_duration);
    let tkhd = build_tkhd(total_duration, width, height);
    let mdhd = build_mdhd(timescale, total_duration);
    let hdlr = build_hdlr_vide();
    let vmhd = build_vmhd();
    let dinf = build_dinf();
    let stsd = build_stsd_jpeg(w16, h16);
    let stts = build_stts(frames.len() as u32, sample_duration);
    let stsc = build_stsc();
    let stsz = build_stsz(&sizes);
    let stco = build_stco(&offsets);

    let mut stbl_body = Vec::new();
    stbl_body.extend_from_slice(&stsd);
    stbl_body.extend_from_slice(&stts);
    stbl_body.extend_from_slice(&stsc);
    stbl_body.extend_from_slice(&stsz);
    stbl_body.extend_from_slice(&stco);
    let stbl = make_box(b"stbl", &stbl_body);

    let mut minf_body = Vec::new();
    minf_body.extend_from_slice(&vmhd);
    minf_body.extend_from_slice(&dinf);
    minf_body.extend_from_slice(&stbl);
    let minf = make_box(b"minf", &minf_body);

    let mut mdia_body = Vec::new();
    mdia_body.extend_from_slice(&mdhd);
    mdia_body.extend_from_slice(&hdlr);
    mdia_body.extend_from_slice(&minf);
    let mdia = make_box(b"mdia", &mdia_body);

    let mut trak_body = Vec::new();
    trak_body.extend_from_slice(&tkhd);
    trak_body.extend_from_slice(&mdia);
    let trak = make_box(b"trak", &trak_body);

    let mut moov_body = Vec::new();
    moov_body.extend_from_slice(&mvhd);
    moov_body.extend_from_slice(&trak);
    let moov = make_box(b"moov", &moov_body);

    let mut out = Vec::with_capacity(ftyp.len() + mdat.len() + moov.len());
    out.extend_from_slice(&ftyp);
    out.extend_from_slice(&mdat);
    out.extend_from_slice(&moov);
    Ok(out)
}

fn make_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let size = (8 + body.len()) as u32;
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&size.to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    out
}

fn make_full_box(kind: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let mut full = Vec::with_capacity(4 + body.len());
    let vf = (u32::from(version) << 24) | (flags & 0x00ff_ffff);
    full.extend_from_slice(&vf.to_be_bytes());
    full.extend_from_slice(body);
    make_box(kind, &full)
}

const IDENTITY_MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

fn build_mvhd(timescale: u32, duration: u32) -> Vec<u8> {
    let mut b = Vec::with_capacity(96);
    b.extend_from_slice(&0u32.to_be_bytes()); // creation_time
    b.extend_from_slice(&0u32.to_be_bytes()); // modification_time
    b.extend_from_slice(&timescale.to_be_bytes());
    b.extend_from_slice(&duration.to_be_bytes());
    b.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // rate 1.0
    b.extend_from_slice(&0x0100u16.to_be_bytes()); // volume 1.0
    b.extend_from_slice(&[0u8; 10]); // reserved
    for m in IDENTITY_MATRIX {
        b.extend_from_slice(&m.to_be_bytes());
    }
    b.extend_from_slice(&[0u8; 24]); // pre_defined
    b.extend_from_slice(&2u32.to_be_bytes()); // next_track_ID
    make_full_box(b"mvhd", 0, 0, &b)
}

fn build_tkhd(duration: u32, width: u32, height: u32) -> Vec<u8> {
    let mut b = Vec::with_capacity(80);
    b.extend_from_slice(&0u32.to_be_bytes()); // creation_time
    b.extend_from_slice(&0u32.to_be_bytes()); // modification_time
    b.extend_from_slice(&1u32.to_be_bytes()); // track_ID
    b.extend_from_slice(&0u32.to_be_bytes()); // reserved
    b.extend_from_slice(&duration.to_be_bytes());
    b.extend_from_slice(&[0u8; 8]); // reserved
    b.extend_from_slice(&0u16.to_be_bytes()); // layer
    b.extend_from_slice(&0u16.to_be_bytes()); // alternate_group
    b.extend_from_slice(&0u16.to_be_bytes()); // volume (video = 0)
    b.extend_from_slice(&0u16.to_be_bytes()); // reserved
    for m in IDENTITY_MATRIX {
        b.extend_from_slice(&m.to_be_bytes());
    }
    b.extend_from_slice(&(width << 16).to_be_bytes());
    b.extend_from_slice(&(height << 16).to_be_bytes());
    // flags: 0x000003 = Track_enabled | Track_in_movie
    make_full_box(b"tkhd", 0, 3, &b)
}

fn build_mdhd(timescale: u32, duration: u32) -> Vec<u8> {
    let mut b = Vec::with_capacity(20);
    b.extend_from_slice(&0u32.to_be_bytes()); // creation_time
    b.extend_from_slice(&0u32.to_be_bytes()); // modification_time
    b.extend_from_slice(&timescale.to_be_bytes());
    b.extend_from_slice(&duration.to_be_bytes());
    b.extend_from_slice(&0x55c4u16.to_be_bytes()); // language "und"
    b.extend_from_slice(&0u16.to_be_bytes()); // pre_defined
    make_full_box(b"mdhd", 0, 0, &b)
}

fn build_hdlr_vide() -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&0u32.to_be_bytes()); // pre_defined
    b.extend_from_slice(b"vide");
    b.extend_from_slice(&[0u8; 12]); // reserved
    b.extend_from_slice(b"VideoHandler\0");
    make_full_box(b"hdlr", 0, 0, &b)
}

fn build_vmhd() -> Vec<u8> {
    let b = [0u8; 8];
    make_full_box(b"vmhd", 0, 1, &b)
}

fn build_dinf() -> Vec<u8> {
    let url = make_full_box(b"url ", 0, 1, &[]);
    let mut dref_body = Vec::with_capacity(4 + url.len());
    dref_body.extend_from_slice(&1u32.to_be_bytes());
    dref_body.extend_from_slice(&url);
    let dref = make_full_box(b"dref", 0, 0, &dref_body);
    make_box(b"dinf", &dref)
}

fn build_stsd_jpeg(width: u16, height: u16) -> Vec<u8> {
    let mut entry = Vec::with_capacity(78);
    entry.extend_from_slice(&[0u8; 6]); // reserved
    entry.extend_from_slice(&1u16.to_be_bytes()); // data_reference_index
    entry.extend_from_slice(&[0u8; 16]); // pre_defined + reserved
    entry.extend_from_slice(&width.to_be_bytes());
    entry.extend_from_slice(&height.to_be_bytes());
    entry.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // horizresolution 72 dpi
    entry.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // vertresolution 72 dpi
    entry.extend_from_slice(&0u32.to_be_bytes()); // reserved
    entry.extend_from_slice(&1u16.to_be_bytes()); // frame_count
    // 32-byte Pascal string compressorname
    let mut cname = [0u8; 32];
    let label = b"Photo - JPEG";
    cname[0] = label.len() as u8;
    cname[1..1 + label.len()].copy_from_slice(label);
    entry.extend_from_slice(&cname);
    entry.extend_from_slice(&0x0018u16.to_be_bytes()); // depth = 24
    entry.extend_from_slice(&0xffffu16.to_be_bytes()); // pre_defined = -1
    let jpeg_box = make_box(b"jpeg", &entry);

    let mut stsd_body = Vec::with_capacity(4 + jpeg_box.len());
    stsd_body.extend_from_slice(&1u32.to_be_bytes());
    stsd_body.extend_from_slice(&jpeg_box);
    make_full_box(b"stsd", 0, 0, &stsd_body)
}

fn build_stts(sample_count: u32, sample_delta: u32) -> Vec<u8> {
    let mut b = Vec::with_capacity(12);
    b.extend_from_slice(&1u32.to_be_bytes());
    b.extend_from_slice(&sample_count.to_be_bytes());
    b.extend_from_slice(&sample_delta.to_be_bytes());
    make_full_box(b"stts", 0, 0, &b)
}

fn build_stsc() -> Vec<u8> {
    let mut b = Vec::with_capacity(16);
    b.extend_from_slice(&1u32.to_be_bytes());
    b.extend_from_slice(&1u32.to_be_bytes()); // first_chunk
    b.extend_from_slice(&1u32.to_be_bytes()); // samples_per_chunk
    b.extend_from_slice(&1u32.to_be_bytes()); // sample_description_index
    make_full_box(b"stsc", 0, 0, &b)
}

fn build_stsz(sizes: &[u32]) -> Vec<u8> {
    let mut b = Vec::with_capacity(8 + sizes.len() * 4);
    b.extend_from_slice(&0u32.to_be_bytes()); // sample_size = 0 (variable)
    b.extend_from_slice(&(sizes.len() as u32).to_be_bytes());
    for &sz in sizes {
        b.extend_from_slice(&sz.to_be_bytes());
    }
    make_full_box(b"stsz", 0, 0, &b)
}

fn build_stco(offsets: &[u32]) -> Vec<u8> {
    let mut b = Vec::with_capacity(4 + offsets.len() * 4);
    b.extend_from_slice(&(offsets.len() as u32).to_be_bytes());
    for &off in offsets {
        b.extend_from_slice(&off.to_be_bytes());
    }
    make_full_box(b"stco", 0, 0, &b)
}

//! 专区（Zone）引擎命令（`sheet.extra["zones"]`）。
//!
//! 依据 `docs/format/02-content-json.md`：
//! - 画布级字段 `zones` 为 `Zone[]` 数组；
//! - 每个专区包含 `id`、`class`、`title`、`attributedTitle`、`position: {x, y}`、
//!   `size: {width, height}`、`items: string[]`、`folded`、`lockRatio`、`autoFitContent`、`style`；
//! - 所有修改经由 `super::fields::{array_field, set_array}` 走 `Op::SetSheetField`，
//!   自动支持撤销/重做与字段位置还原，并原样保留 `style` 及未知字段；
//! - 含富文本 `attributedTitle` 时 `zone.editTitle` 拒绝覆盖，与 `boundary.editTitle` / `rel.editTitle` 一致。

use super::fields::{Owner, array_field, set_array, unknown_shape};
use super::topic_edit::targets;
use super::{Args, flag, id_of, sheet, text};
use crate::{CommandError, Session};
use serde_json::{Map, Value, json};

const ZONES_FIELD: &str = "zones";
const MAX_ABS_COORD: f64 = 10_000_000.0;
/// UNCONFIRMED：原版创建专区时的默认尺寸/位置与复制偏移量尚未经样本固定，
/// 暂取 `(0, 0)`、`320×200` 与 `(+24, +24)`，层序 `arrangeableLayerOrder` 联动亦未建模。
const DEFAULT_ZONE_X: f64 = 0.0;
const DEFAULT_ZONE_Y: f64 = 0.0;
const DEFAULT_ZONE_WIDTH: f64 = 320.0;
const DEFAULT_ZONE_HEIGHT: f64 = 200.0;
const DEFAULT_DUP_OFFSET_X: f64 = 24.0;
const DEFAULT_DUP_OFFSET_Y: f64 = 24.0;

struct ZoneInit {
    id: String,
    title: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    items: Vec<String>,
    folded: bool,
    lock_ratio: bool,
    auto_fit: bool,
}

fn build_zone_value(spec: ZoneInit) -> Value {
    let mut map = Map::new();
    map.insert("id".into(), Value::String(spec.id));
    map.insert("class".into(), Value::String("zone".into()));
    map.insert("title".into(), Value::String(spec.title));
    map.insert("position".into(), json!({ "x": spec.x, "y": spec.y }));
    map.insert(
        "size".into(),
        json!({ "width": spec.width, "height": spec.height }),
    );
    map.insert(
        "items".into(),
        Value::Array(spec.items.into_iter().map(Value::String).collect()),
    );
    map.insert("folded".into(), Value::Bool(spec.folded));
    map.insert("lockRatio".into(), Value::Bool(spec.lock_ratio));
    map.insert("autoFitContent".into(), Value::Bool(spec.auto_fit));
    Value::Object(map)
}

fn opt_f64(args: &Args, name: &str) -> Result<Option<f64>, CommandError> {
    match args.get(name) {
        None => Ok(None),
        Some(v) => v
            .as_f64()
            .map(Some)
            .ok_or_else(|| CommandError::BadArgs(format!("{name} 必须是数字"))),
    }
}

fn validate_coord(v: f64, name: &str) -> Result<f64, CommandError> {
    if !v.is_finite() || v.abs() > MAX_ABS_COORD {
        return Err(CommandError::BadArgs(format!(
            "{name} 必须是有限数且绝对值不超过 {MAX_ABS_COORD}"
        )));
    }
    Ok(v)
}

fn validate_dim(v: f64, name: &str) -> Result<f64, CommandError> {
    if !v.is_finite() || v <= 0.0 || v > MAX_ABS_COORD {
        return Err(CommandError::BadArgs(format!(
            "{name} 必须是大于 0 且不超过 {MAX_ABS_COORD} 的有限数"
        )));
    }
    Ok(v)
}

fn dedup_strings(items: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

fn parse_items_arg(args: &Args) -> Result<Vec<String>, CommandError> {
    let Some(val) = args.get("items") else {
        return Ok(Vec::new());
    };
    let arr = val
        .as_array()
        .ok_or_else(|| CommandError::BadArgs("items 必须是字符串数组".into()))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CommandError::BadArgs("items 中的每一项都必须是非空字符串".into()))?;
        out.push(s.to_string());
    }
    Ok(dedup_strings(out))
}

fn resolve_zone_index(zones: &[Value], args: &Args) -> Result<usize, CommandError> {
    let id = text(args, "zone")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("缺少非空的 zone 参数".into()))?;
    zones
        .iter()
        .position(|z| z.get("id").and_then(Value::as_str) == Some(id))
        .ok_or_else(|| CommandError::BadArgs(format!("找不到专区 {id}")))
}

fn zone_obj(zones: &[Value], idx: usize) -> Result<&Map<String, Value>, CommandError> {
    zones
        .get(idx)
        .and_then(Value::as_object)
        .ok_or_else(|| unknown_shape(ZONES_FIELD))
}

fn zone_obj_mut(zones: &mut [Value], idx: usize) -> Result<&mut Map<String, Value>, CommandError> {
    zones
        .get_mut(idx)
        .and_then(Value::as_object_mut)
        .ok_or_else(|| unknown_shape(ZONES_FIELD))
}

fn zone_id_str(obj: &Map<String, Value>) -> Result<String, CommandError> {
    obj.get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| unknown_shape("zone.id"))
}

fn read_opt_pos_xy(obj: &Map<String, Value>) -> Result<Option<(f64, f64)>, CommandError> {
    let Some(pos_val) = obj.get("position") else {
        return Ok(None);
    };
    let pos = pos_val
        .as_object()
        .ok_or_else(|| unknown_shape("zone.position"))?;
    let x = pos
        .get("x")
        .and_then(Value::as_f64)
        .ok_or_else(|| unknown_shape("zone.position.x"))?;
    let y = pos
        .get("y")
        .and_then(Value::as_f64)
        .ok_or_else(|| unknown_shape("zone.position.y"))?;
    Ok(Some((validate_coord(x, "x")?, validate_coord(y, "y")?)))
}

fn read_opt_size_wh(obj: &Map<String, Value>) -> Result<Option<(f64, f64)>, CommandError> {
    let Some(size_val) = obj.get("size") else {
        return Ok(None);
    };
    let size = size_val
        .as_object()
        .ok_or_else(|| unknown_shape("zone.size"))?;
    let w = size
        .get("width")
        .and_then(Value::as_f64)
        .ok_or_else(|| unknown_shape("zone.size.width"))?;
    let h = size
        .get("height")
        .and_then(Value::as_f64)
        .ok_or_else(|| unknown_shape("zone.size.height"))?;
    Ok(Some((
        validate_dim(w, "width")?,
        validate_dim(h, "height")?,
    )))
}

fn write_pos_xy(obj: &mut Map<String, Value>, x: f64, y: f64) -> Result<(), CommandError> {
    match obj.get_mut("position") {
        Some(Value::Object(pos)) => {
            pos.insert("x".into(), json!(x));
            pos.insert("y".into(), json!(y));
            Ok(())
        }
        None => {
            obj.insert("position".into(), json!({ "x": x, "y": y }));
            Ok(())
        }
        Some(_) => Err(unknown_shape("zone.position")),
    }
}

fn write_size_wh(obj: &mut Map<String, Value>, w: f64, h: f64) -> Result<(), CommandError> {
    match obj.get_mut("size") {
        Some(Value::Object(size)) => {
            size.insert("width".into(), json!(w));
            size.insert("height".into(), json!(h));
            Ok(())
        }
        None => {
            obj.insert("size".into(), json!({ "width": w, "height": h }));
            Ok(())
        }
        Some(_) => Err(unknown_shape("zone.size")),
    }
}

/// 1. `zone.create`：在指定画布创建专区。
pub(super) fn create(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let title = text(args, "title").unwrap_or_default().to_string();
    let x = validate_coord(opt_f64(args, "x")?.unwrap_or(DEFAULT_ZONE_X), "x")?;
    let y = validate_coord(opt_f64(args, "y")?.unwrap_or(DEFAULT_ZONE_Y), "y")?;
    let width = validate_dim(
        opt_f64(args, "width")?.unwrap_or(DEFAULT_ZONE_WIDTH),
        "width",
    )?;
    let height = validate_dim(
        opt_f64(args, "height")?.unwrap_or(DEFAULT_ZONE_HEIGHT),
        "height",
    )?;
    let items = parse_items_arg(args)?;
    let folded = flag(args, "folded").unwrap_or(false);
    let lock_ratio = flag(args, "lockRatio").unwrap_or(false);
    let auto_fit = flag(args, "autoFitContent").unwrap_or(false);

    let mut zones = array_field(session, Owner::Sheet(sheet_idx), ZONES_FIELD)?;
    let id = session.fresh_id();
    let zone = build_zone_value(ZoneInit {
        id: id.clone(),
        title,
        x,
        y,
        width,
        height,
        items,
        folded,
        lock_ratio,
        auto_fit,
    });
    zones.push(zone.clone());
    set_array(session, Owner::Sheet(sheet_idx), ZONES_FIELD, zones)?;
    Ok(json!({ "id": id, "sheetIndex": sheet_idx, "zone": zone }))
}

/// 2. `zone.fromSelection`：从选中的同画布主题创建专区。
pub(super) fn from_selection(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let keys = targets(session, args)?;
    let first = *keys
        .first()
        .ok_or_else(|| CommandError::BadArgs("至少需要选中一个主题".into()))?;
    let inferred_sheet = session
        .doc()
        .sheet_of(first)
        .ok_or_else(|| CommandError::BadArgs("选中主题不在当前文档中".into()))?;
    let sheet_idx = if args.contains_key("sheet") {
        let explicit = sheet(session, args)?;
        if explicit != inferred_sheet {
            return Err(CommandError::BadArgs("选中主题不在指定画布上".into()));
        }
        explicit
    } else {
        inferred_sheet
    };
    for &k in &keys {
        if session.doc().sheet_of(k) != Some(sheet_idx) {
            return Err(CommandError::BadArgs("选中的主题必须在同一画布上".into()));
        }
    }
    let items = dedup_strings(keys.into_iter().map(|k| id_of(session, k)).collect());

    let title = text(args, "title").unwrap_or_default().to_string();
    let x = validate_coord(opt_f64(args, "x")?.unwrap_or(DEFAULT_ZONE_X), "x")?;
    let y = validate_coord(opt_f64(args, "y")?.unwrap_or(DEFAULT_ZONE_Y), "y")?;
    let width = validate_dim(
        opt_f64(args, "width")?.unwrap_or(DEFAULT_ZONE_WIDTH),
        "width",
    )?;
    let height = validate_dim(
        opt_f64(args, "height")?.unwrap_or(DEFAULT_ZONE_HEIGHT),
        "height",
    )?;
    let folded = flag(args, "folded").unwrap_or(false);
    let lock_ratio = flag(args, "lockRatio").unwrap_or(false);
    let auto_fit = flag(args, "autoFitContent").unwrap_or(true);

    let mut zones = array_field(session, Owner::Sheet(sheet_idx), ZONES_FIELD)?;
    let id = session.fresh_id();
    let zone = build_zone_value(ZoneInit {
        id: id.clone(),
        title,
        x,
        y,
        width,
        height,
        items,
        folded,
        lock_ratio,
        auto_fit,
    });
    zones.push(zone.clone());
    set_array(session, Owner::Sheet(sheet_idx), ZONES_FIELD, zones)?;
    Ok(json!({ "id": id, "sheetIndex": sheet_idx, "zone": zone }))
}

/// 3. `zone.editTitle`：编辑专区纯文本标题（拒绝覆盖富文本 `attributedTitle`）。
pub(super) fn edit_title(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let new_title =
        text(args, "title").ok_or_else(|| CommandError::BadArgs("缺少 title".into()))?;
    let mut zones = array_field(session, Owner::Sheet(sheet_idx), ZONES_FIELD)?;
    let idx = resolve_zone_index(&zones, args)?;

    let (zone_id, unchanged) = {
        let obj = zone_obj(&zones, idx)?;
        if obj.get("attributedTitle").is_some_and(|v| !v.is_null()) {
            return Err(CommandError::BadArgs("专区标题含富文本，不能覆盖".into()));
        }
        let id = zone_id_str(obj)?;
        let same = obj.get("title").and_then(Value::as_str) == Some(new_title);
        (id, same)
    };

    if unchanged {
        let zone = zones
            .get(idx)
            .cloned()
            .ok_or_else(|| CommandError::Internal("专区索引越界".into()))?;
        return Ok(json!({ "id": zone_id, "changed": false, "zone": zone }));
    }

    let obj = zone_obj_mut(&mut zones, idx)?;
    obj.insert("title".into(), Value::String(new_title.to_string()));
    let updated = Value::Object(obj.clone());
    set_array(session, Owner::Sheet(sheet_idx), ZONES_FIELD, zones)?;
    Ok(json!({ "id": zone_id, "changed": true, "zone": updated }))
}

/// 4. `zone.resize`：调整专区宽高、位置或锁定纵横比。
pub(super) fn resize(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let req_w = opt_f64(args, "width")?
        .map(|v| validate_dim(v, "width"))
        .transpose()?;
    let req_h = opt_f64(args, "height")?
        .map(|v| validate_dim(v, "height"))
        .transpose()?;
    let req_x = opt_f64(args, "x")?
        .map(|v| validate_coord(v, "x"))
        .transpose()?;
    let req_y = opt_f64(args, "y")?
        .map(|v| validate_coord(v, "y"))
        .transpose()?;
    let req_lock = flag(args, "lockRatio");

    if req_w.is_none()
        && req_h.is_none()
        && req_x.is_none()
        && req_y.is_none()
        && req_lock.is_none()
    {
        return Err(CommandError::BadArgs(
            "zone.resize 至少需要提供 width、height、x、y 或 lockRatio 之一".into(),
        ));
    }

    let mut zones = array_field(session, Owner::Sheet(sheet_idx), ZONES_FIELD)?;
    let idx = resolve_zone_index(&zones, args)?;

    let (zone_id, new_x, new_y, new_w, new_h, new_lock, changed) = {
        let obj = zone_obj(&zones, idx)?;
        let id = zone_id_str(obj)?;
        let cur_lock = obj
            .get("lockRatio")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let eff_lock = req_lock.unwrap_or(cur_lock);
        let cur_pos = read_opt_pos_xy(obj)?;
        let cur_size = read_opt_size_wh(obj)?;

        let (nx, ny) = match (req_x, req_y, cur_pos) {
            (Some(x), Some(y), _) => (x, y),
            (Some(x), None, Some((_, cy))) => (x, cy),
            (None, Some(y), Some((cx, _))) => (cx, y),
            (Some(x), None, None) => (x, DEFAULT_ZONE_Y),
            (None, Some(y), None) => (DEFAULT_ZONE_X, y),
            (None, None, Some((cx, cy))) => (cx, cy),
            (None, None, None) => (DEFAULT_ZONE_X, DEFAULT_ZONE_Y),
        };

        let (nw, nh) = match (req_w, req_h) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => {
                let (cw, ch) = cur_size.ok_or_else(|| {
                    CommandError::BadArgs("专区缺少当前尺寸，无法单边缩放".into())
                })?;
                if eff_lock {
                    (w, validate_dim(w * (ch / cw), "height")?)
                } else {
                    (w, ch)
                }
            }
            (None, Some(h)) => {
                let (cw, ch) = cur_size.ok_or_else(|| {
                    CommandError::BadArgs("专区缺少当前尺寸，无法单边缩放".into())
                })?;
                if eff_lock {
                    (validate_dim(h * (cw / ch), "width")?, h)
                } else {
                    (cw, h)
                }
            }
            (None, None) => cur_size.unwrap_or((DEFAULT_ZONE_WIDTH, DEFAULT_ZONE_HEIGHT)),
        };

        let pos_changed = cur_pos != Some((nx, ny)) && (req_x.is_some() || req_y.is_some());
        let size_changed = cur_size != Some((nw, nh)) && (req_w.is_some() || req_h.is_some());
        let lock_changed = req_lock.is_some() && cur_lock != eff_lock;
        (
            id,
            nx,
            ny,
            nw,
            nh,
            eff_lock,
            pos_changed || size_changed || lock_changed,
        )
    };

    if !changed {
        let zone = zones
            .get(idx)
            .cloned()
            .ok_or_else(|| CommandError::Internal("专区索引越界".into()))?;
        return Ok(json!({ "id": zone_id, "changed": false, "zone": zone }));
    }

    let obj = zone_obj_mut(&mut zones, idx)?;
    if req_x.is_some() || req_y.is_some() {
        write_pos_xy(obj, new_x, new_y)?;
    }
    if req_w.is_some() || req_h.is_some() {
        write_size_wh(obj, new_w, new_h)?;
    }
    if req_lock.is_some() {
        obj.insert("lockRatio".into(), Value::Bool(new_lock));
    }
    let updated = Value::Object(obj.clone());
    set_array(session, Owner::Sheet(sheet_idx), ZONES_FIELD, zones)?;
    Ok(json!({ "id": zone_id, "changed": true, "zone": updated }))
}

/// 5. `zone.autoFit`：设置专区的自动调整大小标志（可选同步写入适配后的位置与尺寸）。
pub(super) fn auto_fit(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let enabled = flag(args, "enabled").unwrap_or(true);
    let req_w = opt_f64(args, "width")?
        .map(|v| validate_dim(v, "width"))
        .transpose()?;
    let req_h = opt_f64(args, "height")?
        .map(|v| validate_dim(v, "height"))
        .transpose()?;
    let req_x = opt_f64(args, "x")?
        .map(|v| validate_coord(v, "x"))
        .transpose()?;
    let req_y = opt_f64(args, "y")?
        .map(|v| validate_coord(v, "y"))
        .transpose()?;

    if req_w.is_some() != req_h.is_some() {
        return Err(CommandError::BadArgs("width 与 height 必须成对提供".into()));
    }
    if req_x.is_some() != req_y.is_some() {
        return Err(CommandError::BadArgs("x 与 y 必须成对提供".into()));
    }

    let mut zones = array_field(session, Owner::Sheet(sheet_idx), ZONES_FIELD)?;
    let idx = resolve_zone_index(&zones, args)?;

    let (zone_id, changed) = {
        let obj = zone_obj(&zones, idx)?;
        let id = zone_id_str(obj)?;
        let auto_changed = obj.get("autoFitContent").and_then(Value::as_bool) != Some(enabled);
        let pos_changed = match (req_x, req_y) {
            (Some(x), Some(y)) => read_opt_pos_xy(obj)? != Some((x, y)),
            _ => false,
        };
        let size_changed = match (req_w, req_h) {
            (Some(w), Some(h)) => read_opt_size_wh(obj)? != Some((w, h)),
            _ => false,
        };
        (id, auto_changed || pos_changed || size_changed)
    };

    if !changed {
        let zone = zones
            .get(idx)
            .cloned()
            .ok_or_else(|| CommandError::Internal("专区索引越界".into()))?;
        return Ok(json!({ "id": zone_id, "changed": false, "zone": zone }));
    }

    let obj = zone_obj_mut(&mut zones, idx)?;
    obj.insert("autoFitContent".into(), Value::Bool(enabled));
    if let (Some(x), Some(y)) = (req_x, req_y) {
        write_pos_xy(obj, x, y)?;
    }
    if let (Some(w), Some(h)) = (req_w, req_h) {
        write_size_wh(obj, w, h)?;
    }
    let updated = Value::Object(obj.clone());
    set_array(session, Owner::Sheet(sheet_idx), ZONES_FIELD, zones)?;
    Ok(json!({ "id": zone_id, "changed": true, "zone": updated }))
}

fn set_folded(session: &mut Session, args: &Args, target: bool) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let mut zones = array_field(session, Owner::Sheet(sheet_idx), ZONES_FIELD)?;
    let idx = resolve_zone_index(&zones, args)?;

    let (zone_id, already) = {
        let obj = zone_obj(&zones, idx)?;
        let id = zone_id_str(obj)?;
        let cur = obj.get("folded").and_then(Value::as_bool).unwrap_or(false);
        (id, cur == target)
    };

    if already {
        let zone = zones
            .get(idx)
            .cloned()
            .ok_or_else(|| CommandError::Internal("专区索引越界".into()))?;
        return Ok(json!({ "id": zone_id, "changed": false, "zone": zone }));
    }

    let obj = zone_obj_mut(&mut zones, idx)?;
    obj.insert("folded".into(), Value::Bool(target));
    let updated = Value::Object(obj.clone());
    set_array(session, Owner::Sheet(sheet_idx), ZONES_FIELD, zones)?;
    Ok(json!({ "id": zone_id, "changed": true, "zone": updated }))
}

/// 6. `zone.fold`：折叠专区。
pub(super) fn fold(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    set_folded(session, args, true)
}

/// 7. `zone.unfold`：展开专区。
pub(super) fn unfold(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    set_folded(session, args, false)
}

/// 8. `zone.duplicate`：复制专区（分配新 ID 并偏移位置，保留样式与未知字段）。
pub(super) fn duplicate(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let dx = validate_coord(opt_f64(args, "dx")?.unwrap_or(DEFAULT_DUP_OFFSET_X), "dx")?;
    let dy = validate_coord(opt_f64(args, "dy")?.unwrap_or(DEFAULT_DUP_OFFSET_Y), "dy")?;
    let copy_items = flag(args, "copyItems").unwrap_or(false);

    let mut zones = array_field(session, Owner::Sheet(sheet_idx), ZONES_FIELD)?;
    let idx = resolve_zone_index(&zones, args)?;

    let mut dup_obj = zone_obj(&zones, idx)?.clone();
    let new_id = session.fresh_id();
    dup_obj.insert("id".into(), Value::String(new_id.clone()));

    let (cur_x, cur_y) = read_opt_pos_xy(&dup_obj)?.unwrap_or((DEFAULT_ZONE_X, DEFAULT_ZONE_Y));
    write_pos_xy(
        &mut dup_obj,
        validate_coord(cur_x + dx, "x")?,
        validate_coord(cur_y + dy, "y")?,
    )?;
    if !copy_items {
        dup_obj.insert("items".into(), Value::Array(Vec::new()));
    }

    let dup_val = Value::Object(dup_obj);
    zones.insert(idx + 1, dup_val.clone());
    set_array(session, Owner::Sheet(sheet_idx), ZONES_FIELD, zones)?;
    Ok(json!({ "id": new_id, "zone": dup_val }))
}

/// 9. `zone.deleteOnly`：仅移除专区容器，保留其中的主题。
pub(super) fn delete_only(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let mut zones = array_field(session, Owner::Sheet(sheet_idx), ZONES_FIELD)?;
    let idx = resolve_zone_index(&zones, args)?;

    let removed_id = zone_id_str(zone_obj(&zones, idx)?)?;
    zones.remove(idx);
    set_array(session, Owner::Sheet(sheet_idx), ZONES_FIELD, zones)?;
    Ok(json!({ "id": removed_id, "deleted": true }))
}

/// 10. `zone.clearContent`：清空专区 `items` 列表（仅解除归属，不删除主题本身）。
pub(super) fn clear_content(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let mut zones = array_field(session, Owner::Sheet(sheet_idx), ZONES_FIELD)?;
    let idx = resolve_zone_index(&zones, args)?;

    let (zone_id, already_empty) = {
        let obj = zone_obj(&zones, idx)?;
        let id = zone_id_str(obj)?;
        let empty = match obj.get("items") {
            None => true,
            Some(Value::Array(arr)) => arr.is_empty(),
            Some(_) => return Err(unknown_shape("zone.items")),
        };
        (id, empty)
    };

    if already_empty {
        let zone = zones
            .get(idx)
            .cloned()
            .ok_or_else(|| CommandError::Internal("专区索引越界".into()))?;
        return Ok(json!({ "id": zone_id, "changed": false, "zone": zone }));
    }

    let obj = zone_obj_mut(&mut zones, idx)?;
    obj.insert("items".into(), Value::Array(Vec::new()));
    let updated = Value::Object(obj.clone());
    set_array(session, Owner::Sheet(sheet_idx), ZONES_FIELD, zones)?;
    Ok(json!({ "id": zone_id, "changed": true, "zone": updated }))
}

/// 11. `zone.createByDrag`：按拖拽矩形 `(x1, y1)` 到 `(x2, y2)` 创建专区。
pub(super) fn create_by_drag(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let x1 = validate_coord(
        opt_f64(args, "x1")?.ok_or_else(|| CommandError::BadArgs("缺少 x1".into()))?,
        "x1",
    )?;
    let y1 = validate_coord(
        opt_f64(args, "y1")?.ok_or_else(|| CommandError::BadArgs("缺少 y1".into()))?,
        "y1",
    )?;
    let x2 = validate_coord(
        opt_f64(args, "x2")?.ok_or_else(|| CommandError::BadArgs("缺少 x2".into()))?,
        "x2",
    )?;
    let y2 = validate_coord(
        opt_f64(args, "y2")?.ok_or_else(|| CommandError::BadArgs("缺少 y2".into()))?,
        "y2",
    )?;
    if (x2 - x1).abs() < f64::EPSILON || (y2 - y1).abs() < f64::EPSILON {
        return Err(CommandError::BadArgs("拖拽矩形宽高必须大于 0".into()));
    }
    let x = x1.min(x2);
    let y = y1.min(y2);
    let width = validate_dim((x2 - x1).abs(), "width")?;
    let height = validate_dim((y2 - y1).abs(), "height")?;
    let title = text(args, "title").unwrap_or_default().to_string();
    let items = parse_items_arg(args)?;

    let mut zones = array_field(session, Owner::Sheet(sheet_idx), ZONES_FIELD)?;
    let id = session.fresh_id();
    let zone = build_zone_value(ZoneInit {
        id: id.clone(),
        title,
        x,
        y,
        width,
        height,
        items,
        folded: false,
        lock_ratio: false,
        auto_fit: false,
    });
    zones.push(zone.clone());
    set_array(session, Owner::Sheet(sheet_idx), ZONES_FIELD, zones)?;
    Ok(json!({ "id": id, "sheetIndex": sheet_idx, "zone": zone }))
}

/// 12. `zone.resizeToFit`：按专区内包含的主题布局包围盒自动调整专区位置与尺寸。
pub(super) fn resize_to_fit(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let padding = opt_f64(args, "padding")?.unwrap_or(24.0);
    if !padding.is_finite() || !(0.0..=1000.0).contains(&padding) {
        return Err(CommandError::BadArgs(
            "padding 必须在 0 到 1000 之间".into(),
        ));
    }
    let mut zones = array_field(session, Owner::Sheet(sheet_idx), ZONES_FIELD)?;
    let idx = resolve_zone_index(&zones, args)?;

    let (zone_id, item_ids, cur_pos, cur_size) = {
        let obj = zone_obj(&zones, idx)?;
        let id = zone_id_str(obj)?;
        let items: Vec<String> = match obj.get("items") {
            None => Vec::new(),
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            Some(_) => return Err(unknown_shape("zone.items")),
        };
        (id, items, read_opt_pos_xy(obj)?, read_opt_size_wh(obj)?)
    };

    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    if !item_ids.is_empty()
        && let Some(layout) = mm_layout::layout_sheet(
            session.doc(),
            sheet_idx,
            &mm_layout::EstimateMeasurer,
            &mm_layout::Metrics::default(),
        )
    {
        for item_id in &item_ids {
            if let Some(key) = session.doc().find(item_id)
                && let Some(node) = layout.nodes.iter().find(|n| n.topic == key)
            {
                let x = f64::from(node.rect.x);
                let y = f64::from(node.rect.y);
                let w = f64::from(node.rect.w);
                let h = f64::from(node.rect.h);
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + w);
                max_y = max_y.max(y + h);
            }
        }
    }

    let (nx, ny, nw, nh) = if min_x.is_finite() {
        (
            validate_coord(min_x - padding, "x")?,
            validate_coord(min_y - padding, "y")?,
            validate_dim((max_x - min_x) + padding * 2.0, "width")?,
            validate_dim((max_y - min_y) + padding * 2.0, "height")?,
        )
    } else {
        let (cx, cy) = cur_pos.unwrap_or((DEFAULT_ZONE_X, DEFAULT_ZONE_Y));
        (cx, cy, 160.0, 80.0)
    };

    let changed = cur_pos != Some((nx, ny)) || cur_size != Some((nw, nh));
    if !changed {
        let zone = zones
            .get(idx)
            .cloned()
            .ok_or_else(|| CommandError::Internal("专区索引越界".into()))?;
        return Ok(json!({ "id": zone_id, "changed": false, "zone": zone }));
    }

    let obj = zone_obj_mut(&mut zones, idx)?;
    write_pos_xy(obj, nx, ny)?;
    write_size_wh(obj, nw, nh)?;
    let updated = Value::Object(obj.clone());
    set_array(session, Owner::Sheet(sheet_idx), ZONES_FIELD, zones)?;
    Ok(json!({ "id": zone_id, "changed": true, "zone": updated }))
}

#[derive(Clone, Copy)]
enum LayerMove {
    Front,
    Back,
    Forward,
    Backward,
}

fn arrange_zone(session: &mut Session, args: &Args, mv: LayerMove) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let mut zones = array_field(session, Owner::Sheet(sheet_idx), ZONES_FIELD)?;
    let idx = resolve_zone_index(&zones, args)?;
    let zone_id = zone_id_str(zone_obj(&zones, idx)?)?;
    let last = zones.len().saturating_sub(1);
    let target = match mv {
        LayerMove::Front => last,
        LayerMove::Back => 0,
        LayerMove::Forward => (idx + 1).min(last),
        LayerMove::Backward => idx.saturating_sub(1),
    };
    if target == idx {
        return Ok(json!({ "id": zone_id, "index": idx, "changed": false }));
    }
    let item = zones.remove(idx);
    zones.insert(target, item);
    set_array(session, Owner::Sheet(sheet_idx), ZONES_FIELD, zones)?;
    Ok(json!({ "id": zone_id, "index": target, "changed": true }))
}

/// 13. `zone.arrangeFront`：专区置于顶层（数组末尾）。
pub(super) fn arrange_front(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    arrange_zone(session, args, LayerMove::Front)
}

/// 14. `zone.arrangeBack`：专区置于底层（数组首位）。
pub(super) fn arrange_back(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    arrange_zone(session, args, LayerMove::Back)
}

/// 15. `zone.arrangeForward`：专区上移一层。
pub(super) fn arrange_forward(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    arrange_zone(session, args, LayerMove::Forward)
}

/// 16. `zone.arrangeBackward`：专区下移一层。
pub(super) fn arrange_backward(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    arrange_zone(session, args, LayerMove::Backward)
}

// ---- #208 zone.autoFit 持续重算（W8 追加）----
//
// 语义（audit #208：「成员变化后自动持续重算」）：
// 任何非几何类编辑命令成功后，引擎在本命令的事务内重算所有
// `autoFitContent = true` 且未折叠的专区几何，使其包围成员主题的布局包围盒
// （padding 与 zone.resizeToFit 一致取 24）。重算产出的 Op 并入同一事务，
// 撤销时成员修改与专区几何原子还原。
//
// 坐标约定：专区 position/size 按布局坐标系解读（未经原版确认，
// docs/observed/03 只固定了字段形态，未逆向坐标原点；本仓库导出裁切
// zone_rect_in_layout 已按布局坐标使用，这里保持一致）。

/// 不参与持续重算的命令：显式几何类命令（用户意图优先，不被尾钩覆盖）、
/// 创建类（初始几何是用户/拖拽给定）与撤销重做。
const AUTOFIT_SKIP_COMMANDS: &[&str] = &[
    "edit.undo",
    "edit.redo",
    "zone.create",
    "zone.fromSelection",
    "zone.createByDrag",
    "zone.resize",
    "zone.resizeToFit",
    "zone.autoFit",
    "zone.duplicate",
];

/// autoFit 适配的成员包围盒留白（与 zone.resizeToFit 默认一致）。
const AUTOFIT_PADDING: f64 = 24.0;

/// 布局先序序列中 `nodes[i]` 整棵子树的包围盒（成员主题的可见后代一并算入，
/// 否则孙主题会伸出专区外）。子树是先序连续段：遇到 depth 回退即结束。
fn subtree_bbox(layout: &mm_layout::SheetLayout, i: usize) -> (f64, f64, f64, f64) {
    let depth = layout.nodes[i].depth;
    let mut end = i + 1;
    while end < layout.nodes.len() && layout.nodes[end].depth > depth {
        end += 1;
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for node in &layout.nodes[i..end] {
        let x = f64::from(node.rect.x);
        let y = f64::from(node.rect.y);
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x + f64::from(node.rect.w));
        max_y = max_y.max(y + f64::from(node.rect.h));
    }
    (min_x, min_y, max_x, max_y)
}

/// 计算一张画布里某专区成员主题（含各自可见子树）的布局包围盒（布局坐标）。
/// 成员缺失或不在布局里（例如父分支被折叠）时跳过。
fn member_bbox(
    doc: &mm_model::Document,
    layout: &mm_layout::SheetLayout,
    items: &[String],
) -> Option<(f64, f64, f64, f64)> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut found = false;
    for id in items {
        let Some(key) = doc.find(id) else { continue };
        let Some(at) = layout.nodes.iter().position(|n| n.topic == key) else {
            continue;
        };
        found = true;
        let (sx0, sy0, sx1, sy1) = subtree_bbox(layout, at);
        min_x = min_x.min(sx0);
        min_y = min_y.min(sy0);
        max_x = max_x.max(sx1);
        max_y = max_y.max(sy1);
    }
    found.then_some((min_x, min_y, max_x, max_y))
}

/// 编辑命令事务内的专区持续适配。失败不致命：无法排版时跳过（如实放弃本轮），
/// 因为临时中间态（如批处理中的引用缺失）不应使整条命令失败。
/// 返回是否有专区几何被重算（供测试与诊断）。
pub(crate) fn autofit_continuous_pass(session: &mut Session, command_id: &str) -> bool {
    if AUTOFIT_SKIP_COMMANDS.contains(&command_id) {
        return false;
    }
    let sheet_count = session.doc().sheets().len();
    let mut touched = false;
    for sheet_idx in 0..sheet_count {
        let zones = session.doc().sheets()[sheet_idx]
            .extra
            .get(ZONES_FIELD)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        // 快速通道：本画布没有任何 autoFit 且未折叠的专区就不用排版。
        let needs_fit = zones.iter().any(|z| {
            z.get("autoFitContent").and_then(Value::as_bool) == Some(true)
                && z.get("folded").and_then(Value::as_bool) != Some(true)
        });
        if !needs_fit {
            continue;
        }
        let Some(layout) = mm_layout::layout_sheet(
            session.doc(),
            sheet_idx,
            &mm_layout::EstimateMeasurer,
            &mm_layout::Metrics::default(),
        ) else {
            continue;
        };
        let mut next = zones.clone();
        let mut sheet_changed = false;
        for (idx, zone) in zones.iter().enumerate() {
            if zone.get("autoFitContent").and_then(Value::as_bool) != Some(true)
                || zone.get("folded").and_then(Value::as_bool) == Some(true)
            {
                continue;
            }
            let items: Vec<String> = zone
                .get("items")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let Some((min_x, min_y, max_x, max_y)) = member_bbox(session.doc(), &layout, &items)
            else {
                continue;
            };
            let nx = min_x - AUTOFIT_PADDING;
            let ny = min_y - AUTOFIT_PADDING;
            let nw = (max_x - min_x) + AUTOFIT_PADDING * 2.0;
            let nh = (max_y - min_y) + AUTOFIT_PADDING * 2.0;
            let cur_x = zone.pointer("/position/x").and_then(Value::as_f64);
            let cur_y = zone.pointer("/position/y").and_then(Value::as_f64);
            let cur_w = zone.pointer("/size/width").and_then(Value::as_f64);
            let cur_h = zone.pointer("/size/height").and_then(Value::as_f64);
            let same = matches!((cur_x, cur_y, cur_w, cur_h), (Some(x), Some(y), Some(w), Some(h))
                if (x - nx).abs() < 0.5 && (y - ny).abs() < 0.5 && (w - nw).abs() < 0.5 && (h - nh).abs() < 0.5);
            if same {
                continue;
            }
            if nx.abs() > MAX_ABS_COORD
                || ny.abs() > MAX_ABS_COORD
                || nw > MAX_ABS_COORD
                || nh > MAX_ABS_COORD
            {
                continue;
            }
            let Some(obj) = next.get_mut(idx).and_then(Value::as_object_mut) else {
                continue;
            };
            write_pos_xy(obj, nx, ny).ok();
            write_size_wh(obj, nw, nh).ok();
            sheet_changed = true;
        }
        if sheet_changed && set_array(session, Owner::Sheet(sheet_idx), ZONES_FIELD, next).is_ok() {
            touched = true;
        }
    }
    touched
}

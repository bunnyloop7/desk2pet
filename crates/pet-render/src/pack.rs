use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use pet_core::{ActionKind, Facing, MotionVariant, Rect, StepOutput};
use serde::{Deserialize, Serialize};

use crate::png::{decode_png, inspect_png_header, MAX_PNG_FILE_BYTES};
use crate::raster::{RgbaBuffer, CACHE_CAP_BYTES};

pub const STANDARD_FRAME_COUNT: usize = 46;
const REQUIRED_CORE_FRAMES: [usize; 5] = [1, 2, 3, 5, 11];
const ALPHA_THRESHOLD: u8 = 16;

const BLOCKED_SCRIPT_EXTENSIONS: [&str; 12] = [
    "jar", "class", "js", "mjs", "xml", "exe", "bat", "cmd", "ps1", "sh", "py", "dll",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackIssue {
    pub file: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackReport {
    pub valid: bool,
    pub prefix: String,
    pub frame_count: usize,
    pub missing_required: Vec<usize>,
    pub missing_optional: Vec<usize>,
    pub ignored_scripts: usize,
    pub estimated_cache_bytes: usize,
    pub errors: Vec<PackIssue>,
}

#[derive(Clone, Debug)]
pub struct SpriteFrame {
    pub rgba: RgbaBuffer,
    /// Normalized opaque bounding box `[0..=1]` for tight click hit-testing.
    pub opaque_bounds: Rect,
    /// Bottommost opaque row normalized `0..=1` so feet sit flush on perches.
    pub foot_baseline: f32,
}

#[derive(Clone, Debug)]
pub struct SpritePack {
    pub report: PackReport,
    frames: BTreeMap<usize, SpriteFrame>,
}

pub fn parse_numbered_png(file_name: &str) -> Option<(String, usize)> {
    let base = file_name.rsplit(['/', '\\']).next()?;
    if base.starts_with('.') || base.contains("..") {
        return None;
    }
    let stem = base
        .strip_suffix(".png")
        .or_else(|| base.strip_suffix(".PNG"))?;
    let digit_start = stem
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_digit())
        .last()?
        .0;
    let num: usize = stem[digit_start..].parse().ok()?;
    if !(1..=STANDARD_FRAME_COUNT).contains(&num) {
        return None;
    }
    let prefix = stem[..digit_start].to_ascii_lowercase();
    Some((prefix, num))
}

pub fn is_blocked_script_name(file_name: &str) -> bool {
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let Some(ext) = base.rsplit('.').next() else {
        return false;
    };
    if ext.len() == base.len() {
        return false;
    }
    let lower = ext.to_ascii_lowercase();
    BLOCKED_SCRIPT_EXTENSIONS.contains(&lower.as_str())
}

fn compute_alpha_metrics(rgba: &RgbaBuffer) -> (Rect, f32) {
    let w = rgba.width as usize;
    let h = rgba.height as usize;
    if w == 0 || h == 0 {
        return (Rect::new(0.0, 0.0, 1.0, 1.0), 1.0);
    }
    let (mut min_x, mut min_y) = (w, h);
    let (mut max_x, mut max_y) = (0usize, 0usize);
    let mut found = false;
    for y in 0..h {
        for x in 0..w {
            let a = rgba.data[(y * w + x) * 4 + 3];
            if a >= ALPHA_THRESHOLD {
                found = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if !found {
        return (Rect::new(0.0, 0.0, 1.0, 1.0), 1.0);
    }
    let rect = Rect::new(
        min_x as f32 / w as f32,
        min_y as f32 / h as f32,
        (max_x - min_x + 1) as f32 / w as f32,
        (max_y - min_y + 1) as f32 / h as f32,
    );
    let baseline = (max_y + 1) as f32 / h as f32;
    (rect, baseline)
}

/// Select the canonical frame number (`1..=46`) for a core `ActionKind` + animation phase.
pub fn frame_number_for(
    action: ActionKind,
    phase: f32,
    stride_phase: f32,
    variation: MotionVariant,
) -> usize {
    let pick = |frames: &[usize], t: f32| -> usize {
        let u = t.rem_euclid(1.0);
        let idx = ((u * frames.len() as f32).floor() as usize).min(frames.len() - 1);
        frames[idx]
    };
    if variation == MotionVariant::Traverse {
        return pick(&[23, 24, 25], stride_phase);
    }
    if variation == MotionVariant::Push {
        return pick(&[34, 35, 36, 37], phase);
    }
    match action {
        ActionKind::Stand => 1,
        ActionKind::Walk | ActionKind::Stalk => pick(&[1, 2, 1, 3], stride_phase),
        ActionKind::Run => pick(&[2, 3], stride_phase),
        ActionKind::Fly => 4,
        ActionKind::GrabStart => 5,
        ActionKind::HoldScruff => 6,
        ActionKind::Squirm => pick(&[6, 7], phase),
        ActionKind::HoldArmpits => 8,
        ActionKind::HoldBelly => 9,
        ActionKind::HoldBottom => 10,
        ActionKind::Sit => 11,
        ActionKind::Climb => pick(&[12, 13, 14], stride_phase),
        ActionKind::LookAt => pick(&[15, 16, 17], phase),
        ActionKind::Peek => 15,
        ActionKind::Stretch => 17,
        ActionKind::Land => 18,
        ActionKind::Splat => 19,
        ActionKind::Loaf => 20,
        ActionKind::Sleep => 21,
        ActionKind::Jump => 22,
        ActionKind::Hang => pick(&[23, 24, 25], phase),
        ActionKind::DangleLegs => pick(&[26, 27, 28, 29], phase),
        ActionKind::PawTap => pick(&[34, 35], phase),
        ActionKind::Startle => 19,
    }
}

fn fallback_candidates(primary: usize) -> &'static [usize] {
    match primary {
        1 => &[1],
        2 | 3 => &[2, 3, 1],
        4 => &[4, 22, 5, 1],
        5..=10 => &[5, 6, 7, 8, 9, 10, 1],
        11 => &[11, 1],
        12..=14 => &[12, 13, 14, 2, 1],
        15..=17 => &[15, 16, 17, 11, 1],
        18 | 19 => &[18, 19, 11, 1],
        20 | 21 => &[20, 21, 11, 1],
        22 => &[22, 4, 2, 1],
        23..=25 => &[23, 24, 25, 12, 5, 1],
        26..=33 => &[26, 27, 28, 29, 11, 1],
        34..=37 => &[34, 35, 36, 37, 2, 1],
        _ => &[1],
    }
}

/// Preflight-validate a list of `(filename, raw_bytes)` entries WITHOUT allocating full RGBA buffers.
pub fn preflight_pack<'a>(
    entries: &[(&'a str, &'a [u8])],
) -> (PackReport, BTreeMap<usize, &'a [u8]>) {
    let mut ignored_scripts = 0usize;
    let mut by_prefix: BTreeMap<String, BTreeMap<usize, (&'a str, &'a [u8])>> = BTreeMap::new();

    for &(name, bytes) in entries {
        if is_blocked_script_name(name) {
            ignored_scripts += 1;
            continue;
        }
        if let Some((prefix, num)) = parse_numbered_png(name) {
            by_prefix
                .entry(prefix)
                .or_default()
                .entry(num)
                .or_insert((name, bytes));
        }
    }

    let (prefix, chosen) = by_prefix
        .into_iter()
        .max_by_key(|(prefix, map)| (map.len(), usize::from(prefix == "shime")))
        .unwrap_or_default();

    let mut errors = Vec::new();
    let mut valid_raw: BTreeMap<usize, &'a [u8]> = BTreeMap::new();
    let mut total_rgba_bytes = 0usize;

    for (num, (name, bytes)) in chosen {
        match inspect_png_header(bytes) {
            Ok(header) => {
                let frame_bytes = header.rgba_bytes().unwrap_or(usize::MAX);
                // Account for decoded frame + flipped/scaled working buffer (2x).
                let projected = total_rgba_bytes.saturating_add(frame_bytes.saturating_mul(2));
                if projected > CACHE_CAP_BYTES {
                    errors.push(PackIssue {
                        file: name.to_string(),
                        reason: format!(
                            "pack memory budget exceeds 32 MiB cap ({projected} bytes)"
                        ),
                    });
                } else {
                    total_rgba_bytes = projected;
                    valid_raw.insert(num, bytes);
                }
            }
            Err(err) => {
                errors.push(PackIssue {
                    file: name.to_string(),
                    reason: err.to_string(),
                });
            }
        }
    }

    let missing_required: Vec<usize> = REQUIRED_CORE_FRAMES
        .into_iter()
        .filter(|n| !valid_raw.contains_key(n))
        .collect();
    let missing_optional: Vec<usize> = (1..=STANDARD_FRAME_COUNT)
        .filter(|n| !REQUIRED_CORE_FRAMES.contains(n) && !valid_raw.contains_key(n))
        .collect();
    let valid = errors.is_empty() && missing_required.is_empty() && !valid_raw.is_empty();

    let report = PackReport {
        valid,
        prefix,
        frame_count: valid_raw.len(),
        missing_required,
        missing_optional,
        ignored_scripts,
        estimated_cache_bytes: total_rgba_bytes,
        errors,
    };
    (report, valid_raw)
}

impl SpritePack {
    pub fn from_entries(entries: &[(&str, &[u8])]) -> Result<Self, Box<PackReport>> {
        let (mut report, valid_raw) = preflight_pack(entries);
        if !report.valid {
            return Err(Box::new(report));
        }
        let mut frames = BTreeMap::new();
        for (num, bytes) in valid_raw {
            match decode_png(bytes) {
                Ok(rgba) => {
                    let (opaque_bounds, foot_baseline) = compute_alpha_metrics(&rgba);
                    frames.insert(
                        num,
                        SpriteFrame {
                            rgba,
                            opaque_bounds,
                            foot_baseline,
                        },
                    );
                }
                Err(err) => {
                    report.errors.push(PackIssue {
                        file: format!("{}{num}.png", report.prefix),
                        reason: err.to_string(),
                    });
                }
            }
        }
        if !report.errors.is_empty() {
            report.valid = false;
            return Err(Box::new(report));
        }
        Ok(Self { report, frames })
    }

    pub fn from_dir(dir: &Path) -> Result<Self, Box<PackReport>> {
        let mut owned: Vec<(String, Vec<u8>)> = Vec::new();
        let mut scan_dirs = vec![dir.to_path_buf()];
        let img_sub = dir.join("img");
        if img_sub.is_dir() && !is_symlink(&img_sub) {
            scan_dirs.push(img_sub);
        }
        for folder in scan_dirs {
            let Ok(read) = fs::read_dir(&folder) else {
                continue;
            };
            for entry in read.flatten() {
                let path = entry.path();
                if is_symlink(&path) || !path.is_file() {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if is_blocked_script_name(name) {
                    owned.push((name.to_string(), Vec::new()));
                    continue;
                }
                if parse_numbered_png(name).is_none() {
                    continue;
                }
                if fs::metadata(&path).is_ok_and(|m| m.len() as usize > MAX_PNG_FILE_BYTES) {
                    owned.push((name.to_string(), Vec::new()));
                    continue;
                }
                if let Ok(bytes) = fs::read(&path) {
                    owned.push((name.to_string(), bytes));
                }
            }
        }
        let borrowed: Vec<(&str, &[u8])> = owned
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        Self::from_entries(&borrowed)
    }

    pub fn frame_for(&self, output: &StepOutput) -> Option<&SpriteFrame> {
        let wanted = frame_number_for(
            output.action,
            output.phase,
            output.stride_phase,
            output.overlay.variation,
        );
        if let Some(frame) = self.frames.get(&wanted) {
            return Some(frame);
        }
        for &candidate in fallback_candidates(wanted) {
            if let Some(frame) = self.frames.get(&candidate) {
                return Some(frame);
            }
        }
        self.frames.values().next()
    }

    /// Rasterize the active sprite frame to `side x side`, flipping for rightward facing,
    /// aligning opaque feet to the ground baseline, and applying carry swing (no stretch per §3.8).
    pub fn rasterize(&self, output: &StepOutput, side: u32, offset: [f32; 2]) -> RgbaBuffer {
        let side = side.clamp(1, 2048);
        let mut out = vec![0u8; (side * side * 4) as usize];
        let Some(sprite) = self.frame_for(output) else {
            return RgbaBuffer {
                width: side,
                height: side,
                data: out,
            };
        };
        let src = &sprite.rgba;
        let sw = src.width as f32;
        let sh = src.height as f32;
        let dst = side as f32;
        let flip_x = output.facing == Facing::Right;
        let swing = output.hold.map_or(0.0, |h| h.swing_angle);
        let (sin, cos) = (-swing).sin_cos();

        // Align the sprite's opaque foot baseline to the canvas ground line (0.93).
        let ground_y = dst * 0.93;
        let scale = (dst * 0.90) / sw.max(sh).max(1.0);
        let pivot_x = dst * 0.5 + offset[0];
        let pivot_y = if output.hold.is_some() {
            dst * 0.45 + offset[1]
        } else {
            ground_y + offset[1]
        };
        let src_pivot_x = sw * 0.5;
        let src_pivot_y = if output.hold.is_some() {
            sh * 0.45
        } else {
            sh * sprite.foot_baseline
        };

        for y in 0..side {
            for x in 0..side {
                let dx = (x as f32 + 0.5) - pivot_x;
                let dy = (y as f32 + 0.5) - pivot_y;
                let rx = (dx * cos - dy * sin) / scale;
                let ry = (dx * sin + dy * cos) / scale;
                let mut sx = src_pivot_x + rx;
                if flip_x {
                    sx = sw - sx;
                }
                let sy = src_pivot_y + ry;
                if sx < 0.0 || sy < 0.0 || sx >= sw - 0.001 || sy >= sh - 0.001 {
                    continue;
                }
                let x0 = sx.floor() as usize;
                let y0 = sy.floor() as usize;
                let x1 = (x0 + 1).min(src.width as usize - 1);
                let y1 = (y0 + 1).min(src.height as usize - 1);
                let fx = sx - x0 as f32;
                let fy = sy - y0 as f32;
                let sample = |px: usize, py: usize| {
                    let i = (py * src.width as usize + px) * 4;
                    [
                        f32::from(src.data[i]),
                        f32::from(src.data[i + 1]),
                        f32::from(src.data[i + 2]),
                        f32::from(src.data[i + 3]),
                    ]
                };
                let c00 = sample(x0, y0);
                let c10 = sample(x1, y0);
                let c01 = sample(x0, y1);
                let c11 = sample(x1, y1);
                let dst_i = ((y * side + x) * 4) as usize;
                for ch in 0..4 {
                    let top = c00[ch] + (c10[ch] - c00[ch]) * fx;
                    let bot = c01[ch] + (c11[ch] - c01[ch]) * fx;
                    out[dst_i + ch] = (top + (bot - top) * fy).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        RgbaBuffer {
            width: side,
            height: side,
            data: out,
        }
    }
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::png::encode_rgba_png;

    fn solid_png(side: u32, r: u8, g: u8, b: u8) -> Vec<u8> {
        let mut rgba = vec![0u8; (side * side * 4) as usize];
        for y in (side / 4)..(side * 3 / 4) {
            for x in (side / 4)..(side * 3 / 4) {
                let i = ((y * side + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[r, g, b, 255]);
            }
        }
        encode_rgba_png(side, side, &rgba)
    }

    #[test]
    fn loads_valid_pack_ignores_scripts_and_computes_alpha_baseline() {
        let p1 = solid_png(32, 220, 80, 60);
        let p2 = solid_png(32, 80, 220, 60);
        let p3 = solid_png(32, 60, 80, 220);
        let p5 = solid_png(32, 220, 220, 60);
        let p11 = solid_png(32, 200, 120, 220);
        let entries: Vec<(&str, &[u8])> = vec![
            ("shime1.png", &p1),
            ("shime2.png", &p2),
            ("shime3.png", &p3),
            ("shime5.png", &p5),
            ("shime11.png", &p11),
            ("Shimeji-ee.jar", b"not-executed"),
            ("actions.xml", b"<script/>"),
            ("run.bat", b"echo no"),
        ];
        let pack = SpritePack::from_entries(&entries).expect("valid core pack");
        assert!(pack.report.valid);
        assert_eq!(pack.report.frame_count, 5);
        assert_eq!(pack.report.ignored_scripts, 3);
        let f1 = pack.frames.get(&1).unwrap();
        assert!((f1.foot_baseline - 0.75).abs() < 0.05);
        assert!((f1.opaque_bounds.x - 0.25).abs() < 0.05);
    }

    #[test]
    fn rejects_broken_pack_and_memory_budget_overflow_before_decoding() {
        let bad = b"not a png";
        let err = SpritePack::from_entries(&[("shime1.png", bad)]).unwrap_err();
        assert!(!err.valid);
        assert_eq!(err.errors.len(), 1);
        assert!(!err.missing_required.is_empty());

        // 46 frames at 512x512 RGBA x2 cache = ~96 MiB > 32 MiB cap, caught at IHDR preflight!
        let mut fake_512_ihdr = Vec::new();
        fake_512_ihdr.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&512u32.to_be_bytes());
        ihdr.extend_from_slice(&512u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        fake_512_ihdr.extend_from_slice(&13u32.to_be_bytes());
        fake_512_ihdr.extend_from_slice(b"IHDR");
        fake_512_ihdr.extend_from_slice(&ihdr);
        let mut crc = 0xFFFF_FFFFu32;
        for &b in b"IHDR".iter().chain(ihdr.iter()) {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
            }
        }
        fake_512_ihdr.extend_from_slice(&(!crc).to_be_bytes());
        let names: Vec<String> = (1..=46).map(|n| format!("shime{n}.png")).collect();
        let entries: Vec<(&str, &[u8])> = names
            .iter()
            .map(|n| (n.as_str(), fake_512_ihdr.as_slice()))
            .collect();
        let (report, _) = preflight_pack(&entries);
        assert!(!report.valid);
        assert!(report.errors.iter().any(|e| e.reason.contains("32 MiB")));
    }

    #[cfg(unix)]
    #[test]
    fn from_dir_ignores_symlinks_and_rejects_oversized_files() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("desk2pet-pack-sec-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let valid = solid_png(16, 200, 100, 80);
        for n in [1, 2, 3, 5] {
            fs::write(root.join(format!("shime{n}.png")), &valid).unwrap();
        }
        // Frame 11 is a symlink -> must be ignored so required frame 11 is missing!
        let outside = root.join("outside.png");
        fs::write(&outside, &valid).unwrap();
        symlink(&outside, root.join("shime11.png")).unwrap();
        let err = SpritePack::from_dir(&root).unwrap_err();
        assert!(!err.valid);
        assert!(err.missing_required.contains(&11));
        let _ = fs::remove_dir_all(&root);
    }
}

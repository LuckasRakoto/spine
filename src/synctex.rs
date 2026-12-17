//! Minimal SyncTeX reader: maps PDF positions to source lines (inverse search,
//! Cmd/Ctrl-click in the preview) and source lines to PDF positions (forward search).

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// One positioned record from the `.synctex` file, in PDF points from the
/// top-left of the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Record {
    /// 0-based page index.
    pub page: usize,
    pub tag: u32,
    pub line: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub depth: f32,
    /// True for boxes (`[`, `(`, `h`, `v`), false for points (`x`, `g`, `k`, `$`).
    pub is_box: bool,
}

#[derive(Debug, Default)]
pub struct Synctex {
    pub inputs: HashMap<u32, PathBuf>,
    pub records: Vec<Record>,
}

/// TeX scaled points per PostScript (big) point.
const SP_PER_BP: f32 = 65_781.76;

impl Synctex {
    /// Load `name.synctex.gz` or `name.synctex`.
    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let text = if path.extension().is_some_and(|e| e == "gz") {
            let mut s = String::new();
            flate2::read::GzDecoder::new(&bytes[..])
                .read_to_string(&mut s)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            s
        } else {
            String::from_utf8_lossy(&bytes).into_owned()
        };
        Ok(Self::parse(&text))
    }

    pub fn parse(text: &str) -> Self {
        let mut st = Synctex::default();
        let mut unit = 1.0f32;
        let mut mag = 1000.0f32;
        let mut x_off = 0.0f32;
        let mut y_off = 0.0f32;
        let mut page: Option<usize> = None;
        let mut in_content = false;
        for line in text.lines() {
            if !in_content {
                if let Some(rest) = line.strip_prefix("Input:") {
                    if let Some((tag, path)) = rest.split_once(':') {
                        if let Ok(tag) = tag.parse() {
                            st.inputs.insert(tag, crate::fsutil::normalize(Path::new(path)));
                        }
                    }
                } else if let Some(v) = line.strip_prefix("Unit:") {
                    unit = v.trim().parse().unwrap_or(1.0);
                } else if let Some(v) = line.strip_prefix("Magnification:") {
                    mag = v.trim().parse().unwrap_or(1000.0);
                } else if let Some(v) = line.strip_prefix("X Offset:") {
                    x_off = v.trim().parse().unwrap_or(0.0);
                } else if let Some(v) = line.strip_prefix("Y Offset:") {
                    y_off = v.trim().parse().unwrap_or(0.0);
                } else if line.starts_with("Content:") {
                    in_content = true;
                }
                continue;
            }
            // Inputs may also appear inside the content section.
            if let Some(rest) = line.strip_prefix("Input:") {
                if let Some((tag, path)) = rest.split_once(':') {
                    if let Ok(tag) = tag.parse() {
                        st.inputs.insert(tag, crate::fsutil::normalize(Path::new(path)));
                    }
                }
                continue;
            }
            let Some(first) = line.chars().next() else { continue };
            match first {
                '{' => page = line[1..].parse::<usize>().ok().map(|p| p.saturating_sub(1)),
                '}' => page = None,
                '[' | '(' | 'h' | 'v' | 'x' | 'k' | 'g' | '$' => {
                    let Some(page) = page else { continue };
                    if let Some(r) = parse_record(&line[1..], page, first, unit * mag / 1000.0, x_off, y_off) {
                        st.records.push(r);
                    }
                }
                _ => {}
            }
        }
        st
    }

    fn tag_for(&self, file: &Path) -> Vec<u32> {
        let file = crate::fsutil::normalize(file);
        let mut tags: Vec<u32> = self.inputs.iter().filter(|(_, p)| **p == file).map(|(t, _)| *t).collect();
        if tags.is_empty() {
            // Fall back to comparing canonical paths (symlinks, /private on macOS…).
            if let Ok(canon) = file.canonicalize() {
                tags = self
                    .inputs
                    .iter()
                    .filter(|(_, p)| p.canonicalize().map(|c| c == canon).unwrap_or(false))
                    .map(|(t, _)| *t)
                    .collect();
            }
        }
        tags
    }

    /// PDF position → (source file, 1-based line).
    pub fn inverse(&self, page: usize, x: f32, y: f32) -> Option<(PathBuf, usize)> {
        let mut best: Option<(&Record, f32, f32)> = None;
        for r in self.records.iter().filter(|r| r.page == page && r.line > 0 && self.inputs.contains_key(&r.tag)) {
            let (dist, area) = if r.is_box && r.width > 0.0 {
                let (x0, x1) = (r.x, r.x + r.width);
                let (y0, y1) = (r.y - r.height, r.y + r.depth);
                let dx = if x < x0 { x0 - x } else if x > x1 { x - x1 } else { 0.0 };
                let dy = if y < y0 { y0 - y } else if y > y1 { y - y1 } else { 0.0 };
                (dx.hypot(dy), r.width * (r.height + r.depth).max(1.0))
            } else {
                // A point record: weigh vertical distance more (lines matter more than columns).
                let dx = (x - r.x).abs();
                let dy = (y - r.y).abs();
                ((dx * 0.25).hypot(dy * 2.0), 0.0)
            };
            let better = match best {
                None => true,
                Some((_, bd, ba)) => dist < bd - 0.01 || ((dist - bd).abs() <= 0.01 && area < ba),
            };
            if better {
                best = Some((r, dist, area));
            }
        }
        let (r, _, _) = best?;
        Some((self.inputs[&r.tag].clone(), r.line as usize))
    }

    /// Source line → (0-based page, x, y) of the first matching record. If
    /// the exact line has no records, the closest following line is used.
    pub fn forward(&self, file: &Path, line: usize) -> Option<(usize, f32, f32)> {
        let tags = self.tag_for(file);
        if tags.is_empty() {
            return None;
        }
        let candidates = self.records.iter().filter(|r| tags.contains(&r.tag));
        let mut best: Option<&Record> = None;
        for r in candidates {
            let rl = r.line as usize;
            let better = match best {
                None => true,
                Some(b) => {
                    let bl = b.line as usize;
                    let score = |l: usize| if l >= line { l - line } else { (line - l) * 4 + 1 };
                    let (s, bs) = (score(rl), score(bl));
                    s < bs || (s == bs && (r.page, r.y as i64) < (b.page, b.y as i64))
                }
            };
            if better {
                best = Some(r);
            }
        }
        best.map(|r| (r.page, r.x, r.y))
    }
}

/// `tag,line[,col]:h,v[:W,H,D]`
fn parse_record(s: &str, page: usize, kind: char, scale: f32, x_off: f32, y_off: f32) -> Option<Record> {
    let mut parts = s.split(':');
    let link = parts.next()?;
    let pos = parts.next()?;
    let size = parts.next();
    let mut l = link.split(',');
    let tag = l.next()?.trim().parse().ok()?;
    let line = l.next()?.trim().parse().ok()?;
    let mut p = pos.split(',');
    let h: f32 = p.next()?.trim().parse().ok()?;
    let v: f32 = p.next()?.trim().parse().ok()?;
    let to_bp = |val: f32| val * scale / SP_PER_BP;
    let (mut w, mut ht, mut d) = (0.0, 0.0, 0.0);
    if let Some(size) = size {
        let mut it = size.split(',').map(|x| x.trim().parse::<f32>().unwrap_or(0.0));
        w = it.next().unwrap_or(0.0);
        ht = it.next().unwrap_or(0.0);
        d = it.next().unwrap_or(0.0);
    }
    let is_box = matches!(kind, '[' | '(' | 'h' | 'v');
    Some(Record {
        page,
        tag,
        line,
        x: to_bp(h) + x_off / SP_PER_BP,
        y: to_bp(v) + y_off / SP_PER_BP,
        width: if is_box { to_bp(w).abs() } else { 0.0 },
        height: if is_box { to_bp(ht) } else { 0.0 },
        depth: if is_box { to_bp(d) } else { 0.0 },
        is_box,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "SyncTeX Version:1
Input:1:/proj/./main.tex
Input:2:/usr/share/texmf/report.cls
Input:30:/proj/./ch/two.tex
Output:pdf
Magnification:1000
Unit:1
X Offset:0
Y Offset:0
Content:
!2401
{1
[1,9:4736286,46220574:26673152,41484288,0
(1,4:8799518,13780254:22609920,943899,264291
x1,4:14263127,13780254
)
(30,1:8799518,20464926:22609920,491520,163840
x30,1:10274081,20464926
x1,5:10965850,20464926
)
]
}1
{2
(30,3:8799518,13780254:22609920,491520,163840
x30,3:9000000,13780254
)
}2
Postamble:
";

    #[test]
    fn parses_inputs_and_records() {
        let s = Synctex::parse(SAMPLE);
        assert_eq!(s.inputs[&1], PathBuf::from("/proj/main.tex"));
        assert_eq!(s.inputs[&30], PathBuf::from("/proj/ch/two.tex"));
        assert_eq!(s.records.len(), 8);
        let first = s.records[0];
        assert!((first.x - 72.0).abs() < 0.01, "1in margin is 72bp, got {}", first.x);
        assert_eq!(first.page, 0);
        assert!(s.records.iter().any(|r| r.page == 1));
    }

    #[test]
    fn inverse_search_finds_line_under_point() {
        let s = Synctex::parse(SAMPLE);
        // y of the second line box: 20464926 sp ≈ 311.1 bp; x inside the box.
        let (file, line) = s.inverse(0, 200.0, 309.0).unwrap();
        assert_eq!(file, PathBuf::from("/proj/ch/two.tex"));
        assert_eq!(line, 1);
        let (file, line) = s.inverse(0, 200.0, 207.0).unwrap();
        assert_eq!(file, PathBuf::from("/proj/main.tex"));
        assert_eq!(line, 4);
        assert!(s.inverse(5, 0.0, 0.0).is_none(), "no records on page 6");
    }

    #[test]
    fn forward_search_finds_page_and_position() {
        let s = Synctex::parse(SAMPLE);
        let (page, _x, y) = s.forward(Path::new("/proj/ch/two.tex"), 3).unwrap();
        assert_eq!(page, 1);
        assert!((y - 209.5).abs() < 1.0, "y = {y}");
        // Line 2 has no records: the next line (3) wins over the previous (1).
        let (page, _, _) = s.forward(Path::new("/proj/./ch/two.tex"), 2).unwrap();
        assert_eq!(page, 1);
        assert!(s.forward(Path::new("/elsewhere.tex"), 1).is_none());
    }

    #[test]
    fn loads_gzip_files() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("main.synctex.gz");
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(SAMPLE.as_bytes()).unwrap();
        std::fs::write(&p, enc.finish().unwrap()).unwrap();
        let s = Synctex::load(&p).unwrap();
        assert_eq!(s.records.len(), 8);
    }

    #[test]
    fn malformed_records_are_skipped() {
        let s = Synctex::parse("Content:\n{1\n(garbage\nx1,2:3,4\n}1\n");
        assert_eq!(s.records.len(), 1);
    }
}

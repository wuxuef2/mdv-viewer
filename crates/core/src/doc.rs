//! 文档状态机：持有当前块序列，负责「文件变了 → 算出一条 Patch」。

use crate::block::{self, Block, OutlineItem};
use crate::patch::Patch;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub struct Doc {
    pub path: PathBuf,
    pub rev: u64,
    pub blocks: Vec<Block>,
    /// 标题大纲，随内容更新
    pub outline: Vec<OutlineItem>,
    pub title: String,
    /// 末尾是否处于「正在写入」状态（源码还没以换行结尾）
    pub tail_draft: bool,
    /// 上次读到的字节数，用于快速判断「根本没变」
    pub last_len: u64,
    pub last_mtime: Option<SystemTime>,
}

impl Doc {
    pub fn open(path: impl Into<PathBuf>) -> std::io::Result<Self> {
        let path = path.into();
        let src = std::fs::read_to_string(&path)?;
        let meta = std::fs::metadata(&path).ok();
        let mut doc = Self::from_src(path, &src, 0);
        doc.last_len = meta.as_ref().map(|m| m.len()).unwrap_or(src.len() as u64);
        doc.last_mtime = meta.and_then(|m| m.modified().ok());
        Ok(doc)
    }

    fn from_src(path: PathBuf, src: &str, rev: u64) -> Self {
        let parsed = block::parse(src);
        Doc {
            title: parsed.title.unwrap_or_else(|| fallback_title(&path)),
            blocks: parsed.blocks,
            outline: parsed.outline,
            tail_draft: parsed.tail_draft,
            path,
            rev,
            last_len: 0,
            last_mtime: None,
        }
    }

    /// 从磁盘重读。内容没实质变化时返回 `None`（这是最热路径，尽量少做事）。
    pub fn reload_from_disk(&mut self) -> std::io::Result<Option<Patch>> {
        let meta = std::fs::metadata(&self.path)?;
        let mtime = meta.modified().ok();

        // 文件大小和 mtime 都没动 → 直接返回，连读都不读
        // 注意：mtime 精度在某些文件系统上很粗，所以只在两者都相同才跳过
        if meta.len() == self.last_len && mtime == self.last_mtime && self.last_mtime.is_some() {
            return Ok(None);
        }

        // 按字节读，再按 UTF-8 边界处理：读失败（例如正被截断）时留待下次
        let bytes = std::fs::read(&self.path)?;
        let src = match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => {
                // 极少数情况下会读到半个多字节字符（文件正在被写），
                // 用 lossy 兜底：宁可显示一个替换符，也不要丢整篇
                String::from_utf8_lossy(e.as_bytes()).into_owned()
            }
        };

        self.last_len = meta.len();
        self.last_mtime = mtime;

        Ok(self.apply_src(&src))
    }

    /// 把一份新的源码合入状态，产出 Patch（无变化则 None）。
    pub fn apply_src(&mut self, src: &str) -> Option<Patch> {
        let parsed = block::parse(src);

        let blocks_same = self.blocks.len() == parsed.blocks.len()
            && self
                .blocks
                .iter()
                .zip(parsed.blocks.iter())
                .all(|(a, b)| a.hash == b.hash);

        if blocks_same {
            if self.tail_draft == parsed.tail_draft {
                return None;
            }
            // 只有「草稿状态」变了（比如末尾补了个换行），指令为空，前端只翻个 class
            self.tail_draft = parsed.tail_draft;
            return Some(Patch {
                rev: self.rev,
                ops: Vec::new(),
                tail_draft: self.tail_draft,
                total: self.blocks.len(),
                outline: None,
            });
        }

        let ops = crate::patch::diff(&self.blocks, &parsed.blocks);
        // 大纲只在真的变了时下发，避免每帧重传几十个标题
        let outline = if self.outline != parsed.outline {
            Some(parsed.outline.clone())
        } else {
            None
        };

        self.rev += 1;
        self.rev = self.rev.max(1);
        self.blocks = parsed.blocks;
        self.outline = parsed.outline;
        self.tail_draft = parsed.tail_draft;
        if let Some(t) = parsed.title {
            self.title = t;
        }

        Some(Patch {
            rev: self.rev,
            ops,
            tail_draft: self.tail_draft,
            total: self.blocks.len(),
            outline,
        })
    }

    /// 当前文档的完整载荷（给前端做整篇渲染）。
    pub fn blocks_html(&self) -> Vec<&str> {
        self.blocks.iter().map(|b| b.html.as_str()).collect()
    }
}

fn fallback_title(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("未命名")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_apply_produces_ops_from_empty() {
        let mut d = Doc::from_src(PathBuf::from("t.md"), "", 0);
        let p = d.apply_src("# 标题\n\n正文\n").expect("should change");
        assert_eq!(d.blocks.len(), 2);
        assert_eq!(p.rev, 1);
        assert!(matches!(p.ops[0], crate::Op::Ins { .. }));
    }

    #[test]
    fn identical_content_is_noop() {
        let mut d = Doc::from_src(PathBuf::from("t.md"), "# a\n", 0);
        assert!(d.apply_src("# a\n").is_none());
    }

    #[test]
    fn tail_draft_toggle_emits_empty_patch() {
        let mut d = Doc::from_src(PathBuf::from("t.md"), "# a\n\n正在写", 0);
        assert!(d.tail_draft);
        let p = d.apply_src("# a\n\n正在写\n").expect("draft flag changes");
        assert!(!p.tail_draft);
        assert!(p.ops.is_empty(), "内容未变，只翻转草稿状态");
        assert_eq!(p.rev, 0, "内容没变就不该涨版本号");
    }

    #[test]
    fn streaming_grows_rev_per_change() {
        let mut d = Doc::from_src(PathBuf::from("r.md"), "", 0);
        let mut src = String::new();
        let mut last = 0;
        for i in 0..5 {
            src.push_str(&format!("- 行 {i}\n"));
            if let Some(p) = d.apply_src(&src) {
                assert!(p.rev > last);
                last = p.rev;
            }
        }
        assert_eq!(last, 5);
    }

    #[test]
    fn title_falls_back_to_filename() {
        let d = Doc::from_src(PathBuf::from("C:/r/audit-report.md"), "没有标题的正文\n", 0);
        assert_eq!(d.title, "audit-report");
    }
}

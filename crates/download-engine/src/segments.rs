//! Хэсгүүдийн (segment) хүснэгт ба dynamic scheduling.
//!
//! * Файлыг `n` тэнцүү хэсэгт хуваана.
//! * Холболт өөрийн хэсгийг дуусгавал хамгийн их үлдэгдэлтэй хэсгийг хоёр хувааж,
//!   хойд хагасыг нь авна (work stealing). Ингэснээр нэг удаан хэсгийг бусад нь хүлээхгүй.
//! * Хэсэг бүр `written` (диск рүү бичигдсэн) болон түүний CRC32-г хадгална.

use mda_common::SegmentRecord;
use std::sync::Mutex;

/// Хэсгийн хамгийн бага хэмжээ: үүнээс жижиг хэсгийг дахин хуваахгүй.
pub const MIN_SPLIT: u64 = 512 * 1024;

#[derive(Debug, Clone)]
struct Seg {
    rec: SegmentRecord,
    /// Одоо бичигдэж буй (reserved) byte — хуваах цэг үүнээс өмнө байж болохгүй.
    inflight: u64,
    assigned: bool,
    failures: u32,
}

impl Seg {
    fn frontier(&self) -> u64 {
        self.rec.start + self.rec.written + self.inflight
    }
}

pub struct SegmentTable {
    segs: Mutex<Vec<Seg>>,
}

/// Worker-т өгөх ажлын мэдээлэл.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Assignment {
    pub index: u32,
    /// Дараагийн татах offset
    pub pos: u64,
    /// Хүсэлтийн төгсгөл (exclusive). Хуваагдвал бодит төгсгөл багасаж болно.
    pub end: u64,
}

impl SegmentTable {
    pub fn from_records(records: Vec<SegmentRecord>) -> Self {
        let mut segs: Vec<Seg> = records
            .into_iter()
            .map(|rec| Seg {
                rec,
                inflight: 0,
                assigned: false,
                failures: 0,
            })
            .collect();
        segs.sort_by_key(|s| s.rec.start);
        SegmentTable {
            segs: Mutex::new(segs),
        }
    }

    /// `total` byte-ийг `parts` хэсэгт хуваана (хэсэг бүр MIN_SPLIT-ээс багагүй).
    pub fn plan(total: u64, parts: u32) -> Vec<SegmentRecord> {
        if total == 0 {
            return vec![SegmentRecord {
                index: 0,
                start: 0,
                end: 0,
                written: 0,
                crc32: 0,
            }];
        }
        let max_parts = (total / MIN_SPLIT).max(1);
        let n = (parts as u64).clamp(1, max_parts);
        let base = total / n;
        let mut out = Vec::with_capacity(n as usize);
        let mut start = 0;
        for i in 0..n {
            let end = if i == n - 1 { total } else { start + base };
            out.push(SegmentRecord {
                index: i as u32,
                start,
                end,
                written: 0,
                crc32: 0,
            });
            start = end;
        }
        out
    }

    pub fn snapshot(&self) -> Vec<SegmentRecord> {
        self.segs.lock().unwrap().iter().map(|s| s.rec.clone()).collect()
    }

    pub fn written_total(&self) -> u64 {
        self.segs.lock().unwrap().iter().map(|s| s.rec.written).sum()
    }

    pub fn all_done(&self) -> bool {
        self.segs.lock().unwrap().iter().all(|s| s.rec.is_done())
    }

    /// Үлдсэн ажилтай (дуусаагүй) хэсгийн тоо.
    pub fn pending_count(&self) -> usize {
        self.segs
            .lock()
            .unwrap()
            .iter()
            .filter(|s| !s.rec.is_done())
            .count()
    }

    /// Хувиарлагдаагүй хэсэг, эсвэл хуваах боломжтой хэсэг байгаа эсэх.
    pub fn has_available_work(&self) -> bool {
        let segs = self.segs.lock().unwrap();
        segs.iter().any(|s| {
            !s.rec.is_done() && (!s.assigned || s.rec.end.saturating_sub(s.frontier()) >= 2 * MIN_SPLIT)
        })
    }

    /// Дараагийн ажлыг авна: эхлээд хувиарлагдаагүй хэсэг, байхгүй бол хамгийн их
    /// үлдэгдэлтэй идэвхтэй хэсгийг хуваана. `allow_split=false` бол хуваахгүй.
    pub fn next_assignment(&self, allow_split: bool) -> Option<Assignment> {
        let mut segs = self.segs.lock().unwrap();
        if let Some(s) = segs
            .iter_mut()
            .filter(|s| !s.assigned && !s.rec.is_done())
            .min_by_key(|s| s.rec.start)
        {
            s.assigned = true;
            return Some(Assignment {
                index: s.rec.index,
                pos: s.rec.start + s.rec.written,
                end: s.rec.end,
            });
        }
        if !allow_split {
            return None;
        }
        // Work stealing
        let (vi, remaining) = segs
            .iter()
            .enumerate()
            .filter(|(_, s)| s.assigned && !s.rec.is_done())
            .map(|(i, s)| (i, s.rec.end.saturating_sub(s.frontier())))
            .max_by_key(|&(_, r)| r)?;
        if remaining < 2 * MIN_SPLIT {
            return None;
        }
        let donor_frontier = segs[vi].frontier();
        let old_end = segs[vi].rec.end;
        // 64 KiB-д тэгшилнэ
        let mid = (donor_frontier + remaining / 2) & !0xFFFF;
        let mid = mid.max(donor_frontier + MIN_SPLIT).min(old_end - MIN_SPLIT);
        segs[vi].rec.end = mid;
        let new_index = segs.iter().map(|s| s.rec.index).max().unwrap_or(0) + 1;
        let new = Seg {
            rec: SegmentRecord {
                index: new_index,
                start: mid,
                end: old_end,
                written: 0,
                crc32: 0,
            },
            inflight: 0,
            assigned: true,
            failures: 0,
        };
        segs.insert(vi + 1, new);
        Some(Assignment {
            index: new_index,
            pos: mid,
            end: old_end,
        })
    }

    /// Ирсэн `len` byte-ээс хэдийг нь бичиж болохыг тооцоолж reserve хийнэ.
    /// Хэсэг хуваагдсан бол бодит төгсгөлөөс хэтрэхгүй. Буцаах утга: (offset, зөвшөөрсөн урт).
    pub fn reserve(&self, index: u32, len: u64) -> (u64, u64) {
        let mut segs = self.segs.lock().unwrap();
        let s = segs.iter_mut().find(|s| s.rec.index == index).expect("segment");
        let off = s.rec.start + s.rec.written;
        let allowed = len.min(s.rec.end.saturating_sub(off));
        s.inflight = allowed;
        (off, allowed)
    }

    /// Диск рүү бичигдсэн өгөгдлийг баталгаажуулна (written ба CRC шинэчилнэ).
    /// Буцаах утга: хэсэг дууссан эсэх.
    pub fn commit(&self, index: u32, data: &[u8]) -> bool {
        let mut segs = self.segs.lock().unwrap();
        let s = segs.iter_mut().find(|s| s.rec.index == index).expect("segment");
        let mut h = crc32fast::Hasher::new_with_initial(s.rec.crc32);
        h.update(data);
        s.rec.crc32 = h.finalize();
        s.rec.written += data.len() as u64;
        s.inflight = 0;
        s.failures = 0;
        s.rec.is_done()
    }

    /// Worker хэсгээс чөлөөлөгдөнө (алдаа эсвэл зогсолт).
    pub fn release(&self, index: u32, failed: bool) -> u32 {
        let mut segs = self.segs.lock().unwrap();
        let s = segs.iter_mut().find(|s| s.rec.index == index).expect("segment");
        s.assigned = false;
        s.inflight = 0;
        if failed {
            s.failures += 1;
        }
        s.failures
    }

    pub fn current_end(&self, index: u32) -> u64 {
        let segs = self.segs.lock().unwrap();
        segs.iter().find(|s| s.rec.index == index).map(|s| s.rec.end).unwrap_or(0)
    }

    /// Хэмжээ нь мэдэгдэхгүй (Content-Length-гүй) таталт дууссан үед хэсгийн төгсгөлийг тогтооно.
    pub fn truncate_unknown(&self, index: u32) {
        let mut segs = self.segs.lock().unwrap();
        if let Some(s) = segs.iter_mut().find(|s| s.rec.index == index) {
            s.rec.end = s.rec.start + s.rec.written;
        }
    }

    /// Хэсгийг эхнээс нь дахин татахаар тэглэнэ (CRC таарахгүй үед).
    pub fn reset_segment(&self, index: u32) {
        let mut segs = self.segs.lock().unwrap();
        if let Some(s) = segs.iter_mut().find(|s| s.rec.index == index) {
            s.rec.written = 0;
            s.rec.crc32 = 0;
            s.inflight = 0;
            s.assigned = false;
        }
    }

    /// Хэсгүүд [0, total)-г давхцалгүй, цоорхойгүй хамарч байгаа эсэх.
    pub fn is_consistent(&self, total: u64) -> bool {
        let segs = self.segs.lock().unwrap();
        let mut pos = 0;
        for s in segs.iter() {
            if s.rec.start != pos || s.rec.end < s.rec.start || s.rec.written > s.rec.len() {
                return false;
            }
            pos = s.rec.end;
        }
        pos == total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_splits_evenly() {
        let p = SegmentTable::plan(10 * 1024 * 1024, 8);
        assert_eq!(p.len(), 8);
        assert_eq!(p[0].start, 0);
        assert_eq!(p.last().unwrap().end, 10 * 1024 * 1024);
        // Жижиг файлыг олон хэсэгт хуваахгүй
        assert_eq!(SegmentTable::plan(1000, 8).len(), 1);
        assert_eq!(SegmentTable::plan(0, 8).len(), 1);
    }

    #[test]
    fn work_stealing_split() {
        let total = 8 * 1024 * 1024;
        let t = SegmentTable::from_records(SegmentTable::plan(total, 1));
        let a = t.next_assignment(true).unwrap();
        assert_eq!((a.pos, a.end), (0, total));
        let (off, n) = t.reserve(a.index, 1024 * 1024);
        assert_eq!((off, n), (0, 1024 * 1024));
        t.commit(a.index, &vec![1u8; n as usize]);
        // Хоёр дахь worker хуваана
        let b = t.next_assignment(true).unwrap();
        assert!(b.pos > 1024 * 1024 && b.end == total);
        assert_eq!(t.current_end(a.index), b.pos);
        assert!(t.is_consistent(total));
        // Анхны worker шинэ төгсгөлөөс хэтэрч бичихгүй
        let remaining_a = b.pos - 1024 * 1024;
        let (_, n2) = t.reserve(a.index, remaining_a + 5000);
        assert_eq!(n2, remaining_a);
        assert!(t.commit(a.index, &vec![2u8; n2 as usize]));
    }

    #[test]
    fn crc_incremental_matches_whole() {
        let t = SegmentTable::from_records(SegmentTable::plan(100, 1));
        let a = t.next_assignment(true).unwrap();
        let data: Vec<u8> = (0..100u8).collect();
        t.reserve(a.index, 40);
        t.commit(a.index, &data[..40]);
        t.reserve(a.index, 60);
        t.commit(a.index, &data[40..]);
        assert_eq!(t.snapshot()[0].crc32, crc32fast::hash(&data));
    }

    #[test]
    fn no_split_of_small_remaining() {
        let t = SegmentTable::from_records(SegmentTable::plan(MIN_SPLIT, 1));
        t.next_assignment(true).unwrap();
        assert!(t.next_assignment(true).is_none());
    }
}

//! Exact changed-block uploads for the packed optical packet. No data is
//! quantized or omitted on first upload, buffer replacement, or asset writes.
use super::super::workstation as packet;
const BLOCK: usize = 128;

// The GPU layout includes immutable asset gaps. The CPU shadow packs the
// three spans together, so their offsets must travel with each update.
pub(super) struct Update<'a> {
    pub gpu_row: usize,
    frame_row: usize,
    pub values: &'a [[f32;4]],
}

pub(super) fn ranges<'a>(rows: &'a [[f32;4]], previous: &[[f32;4]]) -> Vec<Update<'a>> {
    let reusable=rows.len()==packet::FRAME_ROWS&&previous.len()==rows.len();
    let mut result=Vec::new();
    let mut source=0;
    for (destination,range) in packet::upload_ranges(rows) {
        let mut emit = |start: usize, end: usize| result.push(Update {
            gpu_row: destination + start,
            frame_row: source + start,
            values: &range[start..end],
        });
        if !reusable {emit(0,range.len());source+=range.len();continue;}
        let mut first=None;
        for at in (0..range.len()).step_by(BLOCK) {
            let end=(at+BLOCK).min(range.len());
            let same=range[at..end].iter().zip(&previous[source+at..source+end])
                .all(|(a,b)|a.map(f32::to_bits)==b.map(f32::to_bits));
            if !same {first.get_or_insert(at);}
            else if let Some(start)=first.take(){emit(start,at);}
        }
        if let Some(start)=first {emit(start,range.len());}
        source+=range.len();
    }
    result
}

// Commit after all writes have succeeded. A failed submission invalidates
// the shadow in the caller, forcing one complete upload on the next frame.
pub(super) fn commit(shadow: &mut Vec<[f32;4]>, rows: &[[f32;4]], updates: &[Update<'_>]) {
    if shadow.len() != rows.len() {
        shadow.clear();
        shadow.extend_from_slice(rows);
        return;
    }
    for update in updates {
        let start = update.frame_row;
        shadow[start..start + update.values.len()].copy_from_slice(update.values);
    }
}

// Standalone views share one allocation with the material table. Its eye,
// exterior light and mod surfaces all start at or beyond table_start.
pub(super) fn table_write(shadow: &mut Vec<[f32;4]>, table_start: usize) {
    if table_start < packet::STORAGE_BYTES {
        shadow.clear();
    }
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn packed_updates_reconstruct_exact_gpu_contents_without_touching_immutable_gaps() {
        use packet::{FRAME_ROWS,STORAGE_BYTES,STATIC_FRAME_ROWS};
        let old=vec![[0.;4];FRAME_ROWS];let mut new=old.clone();
        for at in [0,127,128,STATIC_FRAME_ROWS-1,STATIC_FRAME_ROWS,crate::workstation::piano_scene::BASE,FRAME_ROWS-1] {
            new[at]=[at as f32,-0.,f32::from_bits(1),0.25];
        }
        let mut expected=vec![[7f32.to_bits();4];STORAGE_BYTES/16];let mut actual=expected.clone();
        for (at,values) in packet::upload_ranges(&old) {
            for (dst,src) in actual[at..at+values.len()].iter_mut().zip(values){*dst=src.map(f32::to_bits);}
        }
        for (at,values) in packet::upload_ranges(&new) {
            for (dst,src) in expected[at..at+values.len()].iter_mut().zip(values){*dst=src.map(f32::to_bits);}
        }
        let changed=ranges(&new,&old);assert!(changed.iter().map(|u|u.values.len()).sum::<usize>()<FRAME_ROWS/4);
        for Update {gpu_row:at,values,..} in changed {
            for (dst,src) in actual[at..at+values.len()].iter_mut().zip(values){*dst=src.map(f32::to_bits);}
        }
        assert_eq!(actual,expected);
        assert!(ranges(&new,&new).is_empty());
        assert_eq!(ranges(&new,&[]).iter().map(|u|u.values.len()).sum::<usize>(),FRAME_ROWS);
        assert_eq!(ranges(&new[..256],&old).len(),1);
    }

    #[test]
    fn standalone_table_updates_preserve_the_sparse_shadow_until_an_overlap() {
        use packet::{FRAME_ROWS, STATIC_FRAME_ROWS, STORAGE_BYTES};
        let mut rows = vec![[0.;4];FRAME_ROWS];
        let mut shadow = Vec::new();
        let initial = ranges(&rows,&shadow);
        commit(&mut shadow,&rows,&initial);
        table_write(&mut shadow,STORAGE_BYTES);
        assert!(ranges(&rows,&shadow).is_empty());
        for i in [0, STATIC_FRAME_ROWS, crate::workstation::piano_scene::BASE, FRAME_ROWS-1] {
            rows[i][2] = -0.;
        }
        let edits = ranges(&rows,&shadow);
        assert_eq!(edits.len(),4);
        assert!(edits.iter().all(|e| e.values.len()<=BLOCK));
        commit(&mut shadow,&rows,&edits);
        table_write(&mut shadow,STORAGE_BYTES+16);
        assert!(ranges(&rows,&shadow).is_empty());
        table_write(&mut shadow,STORAGE_BYTES-16);
        assert!(shadow.is_empty());
        assert_eq!(ranges(&rows,&shadow).iter().map(|u|u.values.len()).sum::<usize>(),FRAME_ROWS);
    }
}

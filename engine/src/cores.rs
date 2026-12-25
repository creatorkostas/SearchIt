//! Picks how many threads lay pages out.
use windows::Win32::System::SystemInformation::{GetLogicalProcessorInformationEx, RelationProcessorCore};

/// One thread for each fast core. Below three, long pages were clearly slower, and Stylo uses
/// at most six.
pub fn layout_threads() -> u64 {
    let mut size = 0;
    // This first call fails by design: it only tells the size.
    let _ = unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, None, &mut size) };
    let mut cores = vec![0u64; (size as usize).div_ceil(8)];
    let read = unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, Some(cores.as_mut_ptr().cast()), &mut size) };
    let bytes = cores.iter().flat_map(|n| n.to_ne_bytes()).take(size as usize).collect::<Vec<_>>();
    if read.is_ok() { fast_cores(&bytes).clamp(3, 6) } else { 3 }
}

/// Counts the cores of the fastest kind. Each record starts with its kind and its size, four
/// bytes each, then the flags and the speed class of a core.
fn fast_cores(mut records: &[u8]) -> u64 {
    let (mut fastest, mut count) = (0, 0);
    while let [_, _, _, _, a, b, c, d, _, class, ..] = *records {
        if class > fastest {
            (fastest, count) = (class, 0);
        }
        count += u64::from(class == fastest);
        let size = u32::from_ne_bytes([a, b, c, d]) as usize;
        records = records.get(size.max(1)..).unwrap_or_default();
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_only_the_fastest_cores() {
        let core = |class| [&[0, 0, 0, 0, 12, 0, 0, 0, 1, class, 0, 0][..]].concat();
        assert_eq!(fast_cores(&[core(0), core(1), core(1), core(0)].concat()), 2);
        assert_eq!(fast_cores(&[core(0), core(0)].concat()), 2);
        assert_eq!(fast_cores(&[]), 0);
        assert!((3..=6).contains(&layout_threads()));
    }
}

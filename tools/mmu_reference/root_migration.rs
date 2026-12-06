// SPDX-License-Identifier: MIT

use std::ops::RangeInclusive;

fn skip_external(
    entries: RangeInclusive<usize>,
    internal: RangeInclusive<usize>,
    callback: impl FnOnce(RangeInclusive<usize>) -> usize,
) -> usize {
    let start = (*entries.start()).max(*internal.start());
    let end = (*entries.end()).min(*internal.end());
    if start <= end {
        assert_eq!(callback(start..=end), end - start + 1);
    }
    entries.end() - entries.start() + 1
}

fn main() {
    let source = [11, 12, 13, 14];
    for old in 1..=4 {
        for new in 1..=4 {
            for lo in 0..6 {
                for hi in lo..6 {
                    let mut destination = [99; 4];
                    let copied = old.min(new);
                    let progress = skip_external(0..=copied - 1, lo..=hi, |range| {
                        let count = range.clone().count();
                        destination[range.clone()].copy_from_slice(&source[range]);
                        count
                    });
                    assert_eq!(progress, copied);
                    if new > old {
                        let progress = skip_external(old..=new - 1, lo..=hi, |range| {
                            let count = range.clone().count();
                            destination[range].fill(0x40);
                            count
                        });
                        assert_eq!(progress, new - old);
                    }
                    print!("{old} {new} {lo} {hi}");
                    for entry in &destination[..new] {
                        print!(" {entry}");
                    }
                    println!();
                }
            }
        }
    }
}

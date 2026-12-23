//! Dividing the items of a multi-line flex container into lines.

/// Greedy line breaking: each line takes items until the next one no longer fits; an item
/// that does not fit on its own takes a line by itself.
pub(crate) fn greedy_line_counts(sizes: &[f64], limit: f64, gap: f64) -> Vec<usize> {
    let mut counts = Vec::new();
    let (mut count, mut used) = (0usize, 0.0);
    for size in sizes {
        if count > 0 && used + gap + size > limit {
            counts.push(count);
            (count, used) = (0, 0.0);
        }
        if count > 0 {
            used += gap;
        }
        used += size;
        count += 1;
    }
    if count > 0 || counts.is_empty() {
        counts.push(count);
    }
    counts
}

/// Balanced line breaking for `flex-wrap: balance` (CSS Flexbox 2 §9.4.1), after Taffy's
/// implementation: keep the greedy line count, but choose the division into that many
/// contiguous lines that minimizes the sum of squared line sizes. No line may exceed `limit`
/// unless it holds a single item. Ties give the most items to the first line, then the
/// second, and so on. (Taffy's zero-sized-item rule is not applied.)
pub(crate) fn balanced_line_counts(sizes: &[f64], limit: f64, gap: f64) -> Vec<usize> {
    let greedy = greedy_line_counts(sizes, limit, gap);
    let (n, lines) = (sizes.len(), greedy.len());
    // The dynamic program is O(lines * n²); very long lines keep the greedy division.
    if lines <= 1 || lines == n || n > 2048 {
        return greedy;
    }
    let mut prefix = vec![0.0; n + 1];
    for (i, size) in sizes.iter().enumerate() {
        prefix[i + 1] = prefix[i] + size.max(0.0);
    }
    let line_cost = |start: usize, end: usize| {
        let size = prefix[end + 1] - prefix[start] + gap * (end - start) as f64;
        if end > start && size > limit {
            f64::INFINITY
        } else {
            size * size
        }
    };
    // best[k][start]: the least cost of dividing items `start..` into `k + 1` lines, with the
    // chosen end of the first of those lines.
    let mut best = vec![vec![(f64::INFINITY, 0usize); n]; lines];
    for (start, entry) in best[0].iter_mut().enumerate() {
        *entry = (line_cost(start, n - 1), n - 1);
    }
    for k in 1..lines {
        for start in 0..n {
            // Leave at least one item for each of the remaining `k` lines; scanning ends
            // from the largest keeps the largest first line on ties.
            let Some(max_end) = (n - 1).checked_sub(k) else {
                continue;
            };
            for end in (start..=max_end).rev() {
                let cost = line_cost(start, end) + best[k - 1][end + 1].0;
                if cost < best[k][start].0 {
                    best[k][start] = (cost, end);
                }
            }
        }
    }
    if !best[lines - 1][0].0.is_finite() {
        return greedy;
    }
    let mut counts = Vec::with_capacity(lines);
    let mut start = 0;
    for k in (0..lines).rev() {
        let end = best[k][start].1;
        counts.push(end - start + 1);
        start = end + 1;
    }
    counts
}

#[cfg(test)]
mod line_tests {
    use super::*;

    #[test]
    fn balanced_lines_keep_the_greedy_count_and_even_out_sizes() {
        // Four 25px items, 10px gaps, 100px column: greedy 3 + 1, balanced 2 + 2.
        assert_eq!(greedy_line_counts(&[25.0; 4], 100.0, 10.0), [3, 1]);
        assert_eq!(balanced_line_counts(&[25.0; 4], 100.0, 10.0), [2, 2]);
        // Ties put the most items in the first line.
        assert_eq!(balanced_line_counts(&[10.0; 5], 30.0, 0.0), [3, 2]);
        // An item wider than the line stays alone.
        assert_eq!(
            greedy_line_counts(&[50.0, 200.0, 50.0], 100.0, 0.0),
            [1, 1, 1]
        );
        assert_eq!(balanced_line_counts(&[], 100.0, 0.0), [0]);
    }
}
